use super::*;
use chrono::{SecondsFormat, Utc};
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize)]
pub(super) struct Replacement {
    old_group_id: String,
    new_group_id: String,
}

pub(super) async fn replace_user_group(
    State(store): State<Store>,
    Path(raw): Path<String>,
    headers: HeaderMap,
    body: std::result::Result<Json<Replacement>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let mut tx = authorized_write(&store, &claims).await?;
    let owner = uuid::Uuid::parse_str(raw.trim())
        .map_err(|_| Error::Contract(400, "", "Invalid user ID"))?
        .to_string();
    let req = body.map_err(|_| INVALID)?.0;
    if req.old_group_id.is_empty() || req.new_group_id.is_empty() {
        return Err(INVALID);
    }
    if req.old_group_id == req.new_group_id {
        return Err(Error::Contract(
            400,
            "SAME_GROUP",
            "old and new group must be different",
        ));
    }
    let count = repo::replace_user_group(
        &store,
        &mut tx,
        &owner,
        &req.old_group_id,
        &req.new_group_id,
    )
    .await?;
    tx.commit().await?;
    Ok(success(json!({"migrated_keys": count})))
}

#[derive(Deserialize)]
pub(super) struct Update {
    group_id: Option<String>,
    group_ids: Option<Vec<String>>,
    reset_rate_limit_usage: Option<bool>,
}

pub(super) async fn update(
    State(store): State<Store>,
    Path(raw): Path<String>,
    headers: HeaderMap,
    body: std::result::Result<Json<Update>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let tx = authorized_write(&store, &claims).await?;
    let id = uuid::Uuid::parse_str(raw.trim())
        .map_err(|_| Error::Contract(400, "", "Invalid API key ID"))?
        .to_string();
    let update = body.map_err(|_| INVALID)?.0;
    let result = save(&store, &claims, tx, &id, update, language(&headers)).await?;
    Ok(success(result))
}

async fn authorized_write(
    store: &Store,
    claims: &auth::AdminProof,
) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let admin = Store::admin_on(&mut tx, claims).await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &admin.id).await? {
        return Err(Error::Contract(
            423,
            "ADMIN_COMPLIANCE_ACK_REQUIRED",
            "administrator compliance acknowledgement is required",
        ));
    }
    Ok(tx)
}

async fn save(
    store: &Store,
    claims: &auth::AdminProof,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    update: Update,
    language: &str,
) -> Result<Value> {
    let owner: String =
        sqlx::query_scalar("SELECT user_id FROM personal_keys WHERE id=? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(MISSING)?;
    let now: chrono::DateTime<Utc> = std::time::SystemTime::now().into();
    let stamp = now.to_rfc3339_opts(SecondsFormat::Micros, true);
    repo::freeze_receipts(store, &mut tx, &owner, id).await?;
    let lang = Some(language);
    let mut reset = None;
    if update.reset_rate_limit_usage == Some(true) {
        sqlx::query("UPDATE personal_keys SET usage_5h='0',usage_1d='0',usage_7d='0',window_5h_us=NULL,window_1d_us=NULL,window_7d_us=NULL,updated_at=? WHERE id=?")
            .bind(&stamp).bind(id).execute(&mut *tx).await?;
        if update.group_id.is_none() {
            reset = Some(repo::read(store, &mut tx, &owner, id, lang).await?);
        }
        // The Go handler completes the reset before it calls the group updater.
        tx.commit().await?;
        tx = authorized_write(store, claims).await?;
        let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM personal_keys WHERE id=? AND user_id=? AND deleted_at IS NULL)").bind(id).bind(&owner).fetch_one(&mut *tx).await?;
        if !exists {
            return Err(MISSING);
        }
    }
    let multiple = update.group_ids.is_some();
    let selection = match update.group_ids {
        Some(ids) => {
            let mut seen = HashSet::new();
            Some(
                ids.into_iter()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                    .collect::<Vec<_>>(),
            )
        }
        None => update.group_id.map(|id| vec![id]),
    };
    let mut grant = None;
    if let Some(selection) = selection {
        let mut primary = None;
        for requested in &selection {
            if requested.is_empty() {
                return Err(Error::Contract(
                    400,
                    "INVALID_GROUP_ID",
                    "group_id must be non-negative",
                ));
            }
            let gid = uuid::Uuid::parse_str(requested)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| requested.clone());
            let (name,status,exclusive,kind):(String,String,bool,String) = sqlx::query_as("SELECT name,status,is_exclusive,subscription_type FROM managed_groups WHERE id=? AND deleted_at IS NULL").bind(&gid).fetch_optional(&mut *tx).await?.ok_or(Error::Contract(404,"GROUP_NOT_FOUND","group not found"))?;
            if status != "active" {
                return Err(Error::Contract(
                    400,
                    "GROUP_NOT_ACTIVE",
                    "target group is not active",
                ));
            }
            if kind == "subscription" {
                let active:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_subscriptions WHERE user_id=? AND group_id=? AND deleted_at IS NULL AND status='active' AND expires_at_us>?)").bind(&owner).bind(&gid).bind(now.timestamp_micros()).fetch_one(&mut *tx).await?;
                if !active {
                    return Err(Error::Contract(
                        400,
                        "SUBSCRIPTION_REQUIRED",
                        "user does not have an active subscription for this group",
                    ));
                }
            } else if exclusive {
                sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES(?,?) ON CONFLICT DO NOTHING").bind(&owner).bind(&gid).execute(&mut *tx).await?;
                grant.get_or_insert((gid.clone(), name));
            }
            primary.get_or_insert(gid);
        }
        sqlx::query("UPDATE personal_keys SET group_id=?,ordered_groups=CASE WHEN ? THEN ? ELSE ordered_groups END,updated_at=? WHERE id=?").bind(primary).bind(multiple).bind(serde_json::to_string(&selection)?).bind(stamp).bind(id).execute(&mut *tx).await?;
    }
    let key = match reset {
        Some(snapshot) => snapshot,
        None => repo::read(store, &mut tx, &owner, id, lang).await?,
    };
    let mut result = json!({"api_key":key,"auto_granted_group_access":grant.is_some()});
    if let Some((id, name)) = grant {
        result["granted_group_id"] = json!(id);
        result["granted_group_name"] = json!(name);
    }
    tx.commit().await?;
    Ok(result)
}
