use super::*;
use crate::subscription_defaults::{Assignment, assign_term};
use axum::extract::{Path, rejection::JsonRejection};
use serde::Deserialize;
use sqlx::{Row, sqlite::SqliteRow};
use uuid::Uuid;

pub(super) const UNAVAILABLE: &str = "target subscription group is unavailable";

#[derive(Deserialize)]
pub(super) struct Confirmation {
    confirm_forfeit_current: Option<bool>,
}

pub(super) async fn handler(
    State((store, zone)): State<(Store, Tz)>,
    Path(id): Path<String>,
    h: HeaderMap,
    body: std::result::Result<Json<Option<Confirmation>>, JsonRejection>,
) -> Result<Json<Value>> {
    store
        .panel_owner_on(&mut *store.0.acquire().await?, &h)
        .await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let uid = owner(&store, &mut tx, &h, true).await?;
    let Json(input) = body.map_err(|_| {
        Error::Rejected(
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
            "invalid request",
        )
    })?;
    if input.and_then(|c| c.confirm_forfeit_current) != Some(true) {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "CONFIRMATION_REQUIRED",
            "immediate activation requires explicit confirmation",
        ));
    }
    let lang = h
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let outcome = execute(&mut tx, &uid, &id, lang, zone).await?;
    tx.commit().await?;
    // Only an unavailable target commits a retry timestamp while returning a conflict.
    outcome.map(ok).ok_or(Error::Rejected(
        StatusCode::CONFLICT,
        "SUBSCRIPTION_ACTIVATION_TARGET_UNAVAILABLE",
        UNAVAILABLE,
    ))
}

async fn execute(
    db: &mut SqliteConnection,
    uid: &str,
    id: &str,
    lang: &str,
    zone: Tz,
) -> Result<Option<Value>> {
    let p = sqlx::query("SELECT * FROM pending_subscriptions WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::Rejected(
            StatusCode::NOT_FOUND,
            "PENDING_SUBSCRIPTION_NOT_FOUND",
            "pending subscription not found",
        ))?;
    if p.try_get::<&str, _>("user_id")? != uid {
        return Err(Error::Rejected(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "no permission for this pending subscription",
        ));
    }
    if p.try_get::<&str, _>("status")? != "PENDING" {
        return Err(Error::Rejected(
            StatusCode::CONFLICT,
            "PENDING_SUBSCRIPTION_NOT_PENDING",
            "subscription is no longer pending",
        ));
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let us = now.timestamp_micros();
    let gid: &str = p.try_get("group_id")?;
    if !target_ready(db, id, gid, us).await? {
        return Ok(None);
    }
    // blocked_by is a historical hint, not an authoritative list of active terms.
    let mut forfeited:Vec<String>=sqlx::query_scalar("UPDATE user_subscriptions SET status='expired',expires_at_us=?1,updated_at_us=?1 WHERE user_id=?2 AND status IN ('active','suspended') AND deleted_at IS NULL AND expires_at_us>?1 AND group_id IN (SELECT id FROM groups WHERE deleted_at IS NULL AND platform=?3 COLLATE NOCASE) RETURNING id").bind(us).bind(uid).bind(p.try_get::<&str,_>("platform")?).fetch_all(&mut *db).await?;
    forfeited.sort_unstable();
    let (sub, updated) = fulfill(db, &p, "immediate", &forfeited, us, zone).await?;
    let detail = receipt_detail(db, uid, &sub, lang, zone, now).await?;
    Ok(Some(
        json!({"activation_status":"active","subscription":detail,"pending_subscription":pending::dto(&updated)?}),
    ))
}

pub(super) async fn target_ready(
    db: &mut SqliteConnection,
    id: &str,
    gid: &str,
    us: i64,
) -> Result<bool> {
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM groups WHERE id=? AND deleted_at IS NULL AND subscription_type='subscription' AND status='active')").bind(gid).fetch_one(&mut *db).await?;
    if !valid {
        sqlx::query("UPDATE pending_subscriptions SET last_error=?,expected_activation_us=?,updated_at_us=? WHERE id=?").bind(UNAVAILABLE).bind(us+300_000_000).bind(us).bind(id).execute(db).await?;
    }
    Ok(valid)
}

pub(super) async fn fulfill(
    db: &mut SqliteConnection,
    p: &SqliteRow,
    mode: &str,
    forfeited: &[String],
    us: i64,
    zone: Tz,
) -> Result<(String, SqliteRow)> {
    let sub = assign_term(
        db,
        Assignment {
            owner: p.try_get("user_id")?,
            gid: p.try_get("group_id")?,
            days: p.try_get("validity_days")?,
            notes: p.try_get("notes")?,
            assigned_by: p.try_get("assigned_by")?,
        },
        us,
        zone,
    )
    .await?;
    grant_cards(db, p, &sub, us).await?;
    let updated=sqlx::query("UPDATE pending_subscriptions SET status='ACTIVATED',activated_subscription_id=?1,activation_mode=?2,forfeited_subscription_ids=?3,activated_at_us=?4,updated_at_us=?4,last_error='' WHERE id=?5 AND status='PENDING' RETURNING *, NULL AS group_name").bind(&sub).bind(mode).bind(json!(forfeited).to_string()).bind(us).bind(p.try_get::<&str,_>("id")?).fetch_one(db).await?;
    Ok((sub, updated))
}

async fn receipt_detail(
    db: &mut SqliteConnection,
    uid: &str,
    sub: &str,
    lang: &str,
    zone: Tz,
    now: DateTime<Utc>,
) -> Result<Value> {
    let mut detail = repo::detail(db, uid, sub, lang, zone, now).await?;
    // The original action embeds a Go service struct; the Vue models use snake_case.
    // Expose only the public projection, never serialize joined users or group configuration.
    for (key, alias) in [
        ("id", "ID"),
        ("user_id", "UserID"),
        ("group_id", "GroupID"),
        ("status", "Status"),
        ("starts_at", "StartsAt"),
        ("expires_at", "ExpiresAt"),
        ("daily_window_start", "DailyWindowStart"),
        ("weekly_window_start", "WeeklyWindowStart"),
        ("monthly_window_start", "MonthlyWindowStart"),
        ("daily_usage_usd", "DailyUsageUSD"),
        ("weekly_usage_usd", "WeeklyUsageUSD"),
        ("monthly_usage_usd", "MonthlyUsageUSD"),
        ("created_at", "CreatedAt"),
        ("updated_at", "UpdatedAt"),
        ("reset_cards", "ResetCards"),
        ("group", "Group"),
    ] {
        detail[alias] = detail[key].clone();
    }
    let (by, at, notes): (Option<String>, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT assigned_by,assigned_at_us,notes FROM user_subscriptions WHERE id=? AND user_id=?",
    )
    .bind(sub)
    .bind(uid)
    .fetch_one(db)
    .await?;
    detail["AssignedBy"] = json!(by);
    detail["AssignedAt"] = json!(at.map(stamp).transpose()?);
    detail["Notes"] = json!(notes.unwrap_or_default());
    detail["DeletedAt"] = Value::Null;
    Ok(detail)
}

fn source(raw: &str, fallback: &str, max: usize) -> String {
    let raw = raw.trim();
    let raw = if raw.is_empty() { fallback } else { raw };
    if raw.len() > max {
        Uuid::new_v5(&Uuid::nil(), raw.as_bytes()).to_string()
    } else {
        raw.to_owned()
    }
}

async fn grant_cards(
    db: &mut SqliteConnection,
    p: &sqlx::sqlite::SqliteRow,
    sub: &str,
    us: i64,
) -> Result<()> {
    let n: i64 = p.try_get("reset_card_count")?;
    if n <= 0 {
        return Ok(());
    }
    let days: i64 = p.try_get("reset_card_validity_days")?;
    if n > 1000 || days > 3650 {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "RESET_CARD_INVALID_INPUT",
            "invalid reset card request",
        ));
    }
    let kind = source(p.try_get("source_type")?, "pending_subscription", 40);
    let key = source(p.try_get("source_id")?, p.try_get("id")?, 128);
    let uid: &str = p.try_get("user_id")?;
    let gid: &str = p.try_get("group_id")?;
    CardGrant {
        sub,
        uid,
        gid,
        kind: &kind,
        source: &key,
        issuer: None,
        n,
        days: if days <= 0 { 30 } else { days },
    }
    .insert(db, us)
    .await?;
    Ok(())
}

pub(super) struct CardGrant<'a> {
    pub sub: &'a str,
    pub uid: &'a str,
    pub gid: &'a str,
    pub kind: &'a str,
    pub source: &'a str,
    pub issuer: Option<&'a str>,
    pub n: i64,
    pub days: i64,
}
impl CardGrant<'_> {
    pub(super) async fn insert(self, db: &mut SqliteConnection, us: i64) -> Result<u64> {
        let Self {
            sub,
            uid,
            gid,
            kind,
            source: key,
            issuer,
            n,
            days,
        } = self;
        let expires = us + days * 86_400_000_000;
        let mismatch:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_reset_cards WHERE source_type=? AND source_id=? AND subscription_id=? AND (user_id<>? OR group_id<>?))").bind(kind).bind(key).bind(sub).bind(uid).bind(gid).fetch_one(&mut *db).await?;
        if mismatch {
            return Err(Error::Unproven);
        }
        let batch = Uuid::now_v7().to_string();
        let mut issued = 0;
        for i in 0..n {
            issued+=sqlx::query("INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us,issued_by) VALUES(?1,?2,?3,?4,'available',?5,?6,?7,?8,?9,?10,?5,?5,?11) ON CONFLICT(source_type,source_id,subscription_id,grant_index) DO NOTHING").bind(Uuid::now_v7().to_string()).bind(sub).bind(uid).bind(gid).bind(us).bind(expires).bind(kind).bind(key).bind(&batch).bind(i).bind(issuer).execute(&mut *db).await?.rows_affected();
        }
        Ok(issued)
    }
}
