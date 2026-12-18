use super::{Error, Result, balance_write, detail, edit, grants, restore, success};
use crate::{Store, auth::Subject, wallet::Amount};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
pub(super) struct Request {
    email: String,
    password: String,
    username: Option<String>,
    notes: Option<String>,
    role: Option<String>,
    balance: Option<Number>,
    balance_type: Option<String>,
    bonus_validity_days: Option<i64>,
    concurrency: Option<i32>,
    rpm_limit: Option<i32>,
    allowed_groups: Option<Vec<Option<String>>>,
}
impl Request {
    fn role(&self) -> &str {
        self.role
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("user")
    }
    fn validate(&self) -> Result<()> {
        if !edit::valid_email(&self.email)
            || self.password.chars().count() < 6
            || self.password.len() > 72
            || self
                .username
                .as_ref()
                .is_some_and(|v| v.len() > 100 || v.contains('\0'))
            || self.notes.as_ref().is_some_and(|v| v.contains('\0'))
            || !matches!(self.role(), "admin" | "user")
            || !matches!(
                self.balance_type.as_deref().unwrap_or(""),
                "" | "bonus" | "recharge"
            )
            || !(0..=3650).contains(&self.bonus_validity_days.unwrap_or_default())
        {
            return Err(Error::Protected("", "Invalid request"));
        }
        Ok(())
    }
}

pub(super) async fn handle(
    State(store): State<Store>,
    h: HeaderMap,
    body: std::result::Result<Json<Request>, JsonRejection>,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut req = {
        let mut db = store.0.acquire().await?;
        let who = Store::admin_on(&mut db, &claims).await?;
        let req = body.map_err(|_| Error::Protected("", "Invalid request"))?.0;
        req.validate()?;
        if req.role() == "admin" {
            crate::proxies::require_admin_step_up(&mut db, &who)
                .await
                .map_err(Error::StepUp)?;
        }
        req
    };
    let hash = edit::hash_password(&store, std::mem::take(&mut req.password)).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let who = Store::admin_on(&mut tx, &claims).await?;
    let (data, id, count) = insert(&mut tx, &who, req, hash).await?;
    tx.commit().await?;
    if crate::subscription_defaults::drain(&store, &id, count, zone)
        .await
        .is_err()
    {
        eprintln!("Created user; unfinished default subscriptions remain queued for recovery");
    }
    Ok(success(data))
}

async fn insert(
    db: &mut SqliteConnection,
    who: &Subject,
    req: Request,
    hash: String,
) -> Result<(Value, String, usize)> {
    let role = req.role();
    if role == "admin" {
        crate::proxies::require_admin_step_up(db, who)
            .await
            .map_err(Error::StepUp)?;
    }
    let (default, subs): (String, String) =
        sqlx::query_as("SELECT default_balance,subscriptions FROM effective_user_creation_policy")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::CreatePolicyUnavailable)?;
    let count =
        crate::subscription_defaults::valid_count(&subs).ok_or(Error::CreatePolicyUnavailable)?;
    let default = Amount::canonical(&default)
        .filter(|v| *v >= Amount::default())
        .ok_or(Error::CreatePolicyUnavailable)?;
    let amount = match &req.balance {
        Some(n) => balance_write::initial_amount(n)?,
        None => default,
    };
    restore::require_email_source(db).await?;
    let taken:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE deleted_at IS NULL AND email=? COLLATE directory_email)").bind(&req.email).fetch_one(&mut *db).await?;
    if taken {
        return Err(Error::EmailExists);
    }
    let id = uuid::Uuid::now_v7().to_string();
    let now:String=sqlx::query_scalar("INSERT INTO users(id,email,password_hash,role,username,concurrency,rpm_limit) VALUES(?,?,?,?,?,?,?) RETURNING created_at").bind(&id).bind(&req.email).bind(hash).bind(role).bind(req.username.as_deref().unwrap_or("")).bind(req.concurrency.unwrap_or_default()).bind(req.rpm_limit.unwrap_or_default()).fetch_one(&mut *db).await?;
    sqlx::query("UPDATE user_directory_profiles SET notes=? WHERE user_id=?")
        .bind(req.notes.as_deref().unwrap_or(""))
        .bind(&id)
        .execute(&mut *db)
        .await?;
    edit::bind_identity(
        db,
        &id,
        &restore::normalized(&req.email),
        &now,
        "user_repo_create",
    )
    .await?;
    let event = if amount > Amount::default() {
        Some(
            credit(
                db,
                &who.id,
                &id,
                amount,
                req.balance_type.as_deref() != Some("recharge"),
            )
            .await?,
        )
    } else {
        None
    };
    sqlx::query("INSERT INTO user_creation_audit(user_id,actor_id,role,created_at,initial_event_id) VALUES(?,?,?,?,?)").bind(&id).bind(&who.id).bind(role).bind(now).bind(event).execute(&mut *db).await?;
    if count > 0 {
        crate::subscription_defaults::enqueue(db, &id, &subs, false).await?;
    }
    let groups = match req.allowed_groups {
        Some(raw) => Some(grants::replace(db, &id, raw).await?),
        None => None,
    };
    let mut data = detail::read(db, &id, true).await?;
    // POST returns the service's in-memory DTO; a subsequent GET reads DB defaults.
    data["balance_notify_enabled"] = json!(false);
    data["balance_notify_threshold_type"] = json!("");
    data["allowed_groups"] = json!(groups);
    Ok((data, id, count))
}

async fn credit(
    db: &mut SqliteConnection,
    actor: &str,
    id: &str,
    amount: Amount,
    bonus: bool,
) -> Result<String> {
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let event = uuid::Uuid::now_v7().to_string();
    let zero = Amount::default().text();
    let value = amount.text();
    let (r, b) = if bonus {
        (&zero, &value)
    } else {
        (&value, &zero)
    };
    if bonus {
        sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?,?,?3,?3,'user_initial_balance',?2,'active',?4,?4)").bind(uuid::Uuid::now_v7().to_string()).bind(id).bind(&value).bind(now).execute(&mut *db).await?;
    }
    let changed = sqlx::query(
        "UPDATE wallet_balances SET recharge_balance=?,bonus_balance=? WHERE user_id=?",
    )
    .bind(r)
    .bind(b)
    .bind(id)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(Error::BatchWrite);
    }
    sqlx::query("INSERT INTO admin_wallet_events(id,user_id,actor_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,source_id,notes,created_at_us) VALUES(?1,?2,?3,'credit',?4,?5,?6,?7,?5,?7,?6,?2,'',?8)").bind(&event).bind(id).bind(actor).bind(value.as_str()).bind(r).bind(b).bind(&zero).bind(now).execute(db).await?;
    Ok(event)
}
