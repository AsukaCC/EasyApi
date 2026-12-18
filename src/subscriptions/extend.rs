use super::*;
use axum::{
    Json,
    extract::{Path, rejection::JsonRejection},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DAY: i64 = 86_400_000_000;
const MAX_EXPIRES_US: i64 = 4_102_444_799_000_000;

#[derive(Deserialize, Serialize)]
pub(super) struct Input {
    days: i64,
}

const BAD: Error = Error::Rejected(
    StatusCode::BAD_REQUEST,
    "INVALID_REQUEST",
    "days must be an integer between -36500 and 36500",
);
const UNAVAILABLE: Error = Error::Rejected(
    StatusCode::SERVICE_UNAVAILABLE,
    "IDEMPOTENCY_STORE_UNAVAILABLE",
    "idempotency store unavailable",
);

fn now_us() -> i64 {
    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}

fn fingerprint(actor_scope: &str, id: &str, input: &Input) -> Result<String> {
    let body = serde_json::to_string(input).map_err(|_| Error::Storage)?;
    Ok(hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/subscriptions/:id/extend\n{actor_scope}\n{{\"subscription_id\":\"{id}\",\"body\":{body}}}"
    ))))
}

async fn require_source(db: &mut SqliteConnection) -> Result<()> {
    repo::policy(db, true, true).await?;
    let proven: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config)) OR EXISTS(SELECT 1 FROM certified_payment_config JOIN legacy_admin_extend_manifest USING(singleton,source_id))"
    ).fetch_one(db).await?;
    if !proven {
        return Err(Error::Unproven);
    }
    Ok(())
}

async fn replay(db: &mut SqliteConnection, key: &str, fp: &str, id: &str) -> Result<Option<Value>> {
    let now = now_us();
    sqlx::query("DELETE FROM admin_extend_requests WHERE id IN (SELECT id FROM admin_extend_requests WHERE expires_us<=?1 LIMIT 128) OR (key_hash=?2 AND expires_us<=?1)")
        .bind(now)
        .bind(key)
        .execute(&mut *db)
        .await?;
    let stored = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT fingerprint,response FROM admin_extend_requests WHERE key_hash=?",
    )
    .bind(key)
    .fetch_optional(&mut *db)
    .await?;
    verify_replay(stored, fp, id)
}

fn verify_replay(
    stored: Option<(String, Option<String>)>,
    fp: &str,
    id: &str,
) -> Result<Option<Value>> {
    let Some((prior, receipt)) = stored else {
        return Ok(None);
    };
    if prior != fp {
        return Err(Error::Rejected(
            StatusCode::CONFLICT,
            "IDEMPOTENCY_KEY_CONFLICT",
            "idempotency key reused with different payload",
        ));
    }
    let data: Value =
        serde_json::from_str(receipt.as_deref().ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?;
    if data["id"].as_str() != Some(id) {
        return Err(UNAVAILABLE);
    }
    Ok(Some(data))
}

fn legacy_namespace(actor_scope: &str) -> String {
    format!(
        "scoped-admin:{}",
        hex::encode(Sha256::digest(format!(
            "admin.subscriptions.extend\0{actor_scope}"
        )))
    )
}

#[cfg(feature = "legacy-postgres")]
pub fn legacy_extend_namespace(id: &str, policy: &str) -> anyhow::Result<String> {
    let policy = serde_json::from_str(policy)?;
    let actor = auth::scoped::receipt_actor_scope(id, &policy)
        .map_err(|_| anyhow::anyhow!("invalid admin key policy"))?;
    Ok(legacy_namespace(&actor))
}

fn adjusted_expiry(base: i64, days: i64, zone: Tz) -> Result<i64> {
    let wall = time(base)?
        .with_timezone(&zone)
        .naive_local()
        .checked_add_signed(chrono::Duration::days(days))
        .ok_or(Error::Storage)?;
    Ok(crate::usage_history::wall(wall, zone).min(MAX_EXPIRES_US))
}

pub(super) async fn apply(
    db: &mut SqliteConnection,
    id: &str,
    days: i64,
    now: i64,
    zone: Tz,
) -> Result<Value> {
    let row: Option<(String, String, i64, String)> = sqlx::query_as(
        "SELECT user_id,group_id,expires_at_us,status FROM user_subscriptions WHERE id=? AND deleted_at IS NULL"
    ).bind(id).fetch_optional(&mut *db).await?;
    let Some((uid, gid, expires, status)) = row else {
        return Err(admin::NOT_FOUND);
    };
    let expired = expires <= now;
    if expired && days < 0 {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "CANNOT_SHORTEN_EXPIRED",
            "cannot shorten an expired subscription",
        ));
    }
    let base = if expired { now } else { expires };
    let next = adjusted_expiry(base, days, zone)?;
    if next <= now {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "ADJUST_WOULD_EXPIRE",
            "adjustment would result in expired subscription (remaining days must be > 0)",
        ));
    }
    let next_status = if status == "expired" {
        "active"
    } else {
        status.as_str()
    };
    sqlx::query("UPDATE user_subscriptions SET expires_at_us=?,status=?,updated_at_us=? WHERE id=? AND deleted_at IS NULL")
        .bind(next).bind(next_status).bind(now).bind(id).execute(&mut *db).await?;
    let platform = sqlx::query_scalar::<_, Option<String>>(
        "SELECT platform FROM groups WHERE id=? AND deleted_at IS NULL",
    )
    .bind(&gid)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::Rejected(
        StatusCode::NOT_FOUND,
        "GROUP_NOT_FOUND",
        "group not found",
    ))?
    .unwrap_or_default()
    .trim()
    .to_lowercase();
    if !platform.is_empty() {
        let blocker = crate::subscription_defaults::blocker(db, &uid, &platform, now).await?;
        let (blocked_by, expected) = blocker.map_or((None, now), |(id, end)| (Some(id), end));
        sqlx::query("UPDATE pending_subscriptions SET blocked_by=?,expected_activation_us=?,updated_at_us=? WHERE user_id=? AND platform=? AND status='PENDING'")
            .bind(blocked_by).bind(expected).bind(now).bind(&uid).bind(&platform).execute(&mut *db).await?;
    }
    admin::read_detail(db, id, zone, admin::Projection::MutationReceipt).await
}

pub(super) async fn handler(
    State((store, zone)): State<(Store, Tz)>,
    Path(raw): Path<String>,
    h: HeaderMap,
    credential: auth::scoped::AdminCredential,
    body: std::result::Result<Json<Input>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let access = admin::authorize_mutation(
        &mut tx,
        &credential,
        auth::scoped::ScopedPermission::SubscriptionExtend,
    )
    .await?;
    require_source(&mut tx).await?;
    let id = admin::canonical(&raw).ok_or(Error::InvalidId)?;
    let input = body.map_err(|_| BAD)?.0;
    if input.days == 0 || !(-36_500..=36_500).contains(&input.days) {
        return Err(BAD);
    }
    let raw_digest = consume::key(&h)?;
    let key = raw_digest.as_ref().map(|digest| match &access.key_scope {
        None => digest.clone(),
        Some(scope) => hex::encode(Sha256::digest(format!("{scope}\0{digest}"))),
    });
    let scoped = access.key_scope.is_some();
    let actor_scope = access
        .key_scope
        .unwrap_or_else(|| format!("admin:{}", access.actor));
    let fp = fingerprint(&actor_scope, &id, &input)?;
    let mut stored = match key.as_deref() {
        Some(key) => replay(&mut tx, key, &fp, &id).await?,
        None => None,
    };
    if stored.is_none()
        && scoped
        && let Some(digest) = raw_digest
    {
        let unproven:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_admin_extend_manifest WHERE scoped_records IS NULL)").fetch_one(&mut *tx).await?;
        if unproven {
            return Err(Error::Unproven);
        }
        let old = sqlx::query_as("SELECT fingerprint,extend_response FROM legacy_scoped_admin_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
            .bind(legacy_namespace(&actor_scope)).bind(digest).bind(now_us()).fetch_optional(&mut *tx).await?;
        stored = verify_replay(old, &fp, &id)?;
    }
    if let Some(data) = stored {
        tx.commit().await?;
        let mut response = ok(access.projection.receipt(data)?).into_response();
        response
            .headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
        return Ok(response);
    }
    let data = apply(&mut tx, &id, input.days, now_us(), zone).await?;
    if let Some(key) = key.as_deref() {
        save(&mut tx, key, &fp, &data).await?;
    }
    tx.commit().await?;
    Ok(ok(access.projection.receipt(data)?).into_response())
}

async fn save(db: &mut SqliteConnection, key: &str, fp: &str, data: &Value) -> Result<()> {
    sqlx::query("INSERT INTO admin_extend_requests(key_hash,fingerprint,expires_us,response) VALUES(?,?,?,?)").bind(key).bind(fp).bind(now_us()+DAY).bind(data.to_string()).execute(db).await?;
    Ok(())
}

// Imported relation snapshots may contain private fields. Only attach the same, independently
// projected public DTO if it matches the source digest; never synthesize a newer profile.
#[cfg(feature = "legacy-postgres")]
pub async fn checked_receipt(
    db: &mut SqliteConnection,
    mut receipt: Value,
) -> std::result::Result<Option<Value>, sqlx::Error> {
    let Some(id) = receipt["id"].as_str() else {
        return Ok(None);
    };
    let current = match admin::read_detail(
        db,
        id,
        chrono_tz::UTC,
        admin::Projection::MutationReceipt,
    )
    .await
    {
        Ok(data) => data,
        Err(Error::Rejected(StatusCode::NOT_FOUND, ..)) => return Ok(None),
        Err(_) => {
            return Err(sqlx::Error::Protocol(
                "cannot verify historical subscription projection".into(),
            ));
        }
    };
    for k in ["user_id", "group_id"] {
        if receipt[k] != current[k] {
            return Ok(None);
        }
    }
    for k in ["user", "assigned_by_user", "group"] {
        if let Some(expected) = receipt.get(k) {
            let Some(safe) = current.get(k) else {
                return Ok(None);
            };
            if Some(hex::encode(Sha256::digest(safe.to_string())).as_str()) != expected.as_str() {
                return Ok(None);
            }
            receipt[k] = safe.clone();
        }
    }
    Ok(Some(receipt))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_calendar_days_across_dst() {
        let us = |s| DateTime::parse_from_rfc3339(s).unwrap().timestamp_micros();
        let early = us("2026-03-07T12:00:00-05:00");
        let late = us("2026-03-08T12:00:00-04:00");
        assert_eq!(
            adjusted_expiry(early, 1, chrono_tz::America::New_York).ok(),
            Some(late)
        );
        assert_eq!(
            adjusted_expiry(late, -1, chrono_tz::America::New_York).ok(),
            Some(early)
        );
    }
}
