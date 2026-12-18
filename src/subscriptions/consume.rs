use super::*;
use axum::extract::Path;
use sha2::{Digest, Sha256};

const FORBIDDEN: Error = Error::Rejected(
    StatusCode::FORBIDDEN,
    "RESET_CARD_FORBIDDEN",
    "reset card cannot be used for this subscription",
);
const NO_CARD: Error = Error::Rejected(
    StatusCode::CONFLICT,
    "RESET_CARD_NOT_AVAILABLE",
    "no usable reset card is available for this subscription",
);
const INVALID_KEY: Error = Error::Rejected(
    StatusCode::BAD_REQUEST,
    "IDEMPOTENCY_KEY_INVALID",
    "idempotency key is invalid",
);
const DAY_US: i64 = 86_400_000_000;

pub(super) fn key(h: &HeaderMap) -> Result<Option<String>> {
    let mut keys = h.get_all("idempotency-key").iter();
    let Some(raw) = keys.next() else {
        return Ok(None);
    };
    let raw = raw.to_str().map_err(|_| INVALID_KEY)?.trim();
    if keys.next().is_some() || raw.len() > 128 || !raw.bytes().all(|b| (33..=126).contains(&b)) {
        return Err(INVALID_KEY);
    }
    Ok((!raw.is_empty()).then(|| hex::encode(Sha256::digest(raw))))
}
pub fn fingerprint(uid: &str, id: &str) -> String {
    // Match Go json.Marshal string escaping in the fingerprint (normal upstream IDs are UUIDs).
    let payload = json!({"subscription_id":id})
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/subscriptions/:id/reset-card\nuser:{uid}\n{payload}"
    )))
}
async fn require_source(db: &mut SqliteConnection) -> Result<()> {
    let known:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config)) OR EXISTS(SELECT 1 FROM certified_payment_config JOIN legacy_reset_card_manifest USING(singleton,source_id) JOIN legacy_reset_replay_manifest USING(singleton,source_id))").fetch_one(db).await?;
    if !known {
        return Err(Error::Unproven);
    }
    Ok(())
}

pub(super) async fn handler(
    State((store, zone)): State<(Store, Tz)>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    // Reject unauthenticated requests without queuing for SQLite's single writer.
    store
        .panel_owner_on(&mut *store.0.acquire().await?, &h)
        .await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let uid = owner(&store, &mut tx, &h, true).await?;
    require_source(&mut tx).await?;
    let key = key(&h)?;
    let lang = h
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|x| x.to_str().ok())
        .unwrap_or("");
    let (data, replay) = execute(&mut tx, &uid, &id, key.as_deref(), lang, zone).await?;
    tx.commit().await?;
    let mut r = ok(data).into_response();
    if replay {
        r.headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
    }
    Ok(r)
}

async fn execute(
    db: &mut SqliteConnection,
    uid: &str,
    id: &str,
    key: Option<&str>,
    lang: &str,
    zone: Tz,
) -> Result<(Value, bool)> {
    let fp = fingerprint(uid, id);
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let us = now.timestamp_micros();
    if let Some(k) = key {
        sqlx::query("DELETE FROM reset_card_replays WHERE key_hash IN (SELECT key_hash FROM reset_card_replays WHERE expires_us<=? LIMIT 128) OR (key_hash=? AND expires_us<=?)").bind(us).bind(k).bind(us).execute(&mut *db).await?;
        if let Some((prior, body)) = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT fingerprint,response FROM reset_card_replays WHERE key_hash=?",
        )
        .bind(k)
        .fetch_optional(&mut *db)
        .await?
        {
            if prior != fp {
                return Err(Error::Rejected(
                    StatusCode::CONFLICT,
                    "IDEMPOTENCY_KEY_CONFLICT",
                    "idempotency key reused with different payload",
                ));
            }
            let data = serde_json::from_str(body.as_deref().ok_or(Error::Rejected(
                StatusCode::SERVICE_UNAVAILABLE,
                "IDEMPOTENCY_STORE_UNAVAILABLE",
                "idempotency store unavailable",
            ))?)
            .map_err(|_| Error::Storage)?;
            return Ok((data, true));
        }
    }
    apply(db, uid, id, us).await?;
    let sub = repo::detail(db, uid, id, lang, zone, now).await?;
    let data = json!({"reset_at":stamp(us)?,"weekly_window_end":stamp(us+7*DAY_US)?,"reset_cards":sub["reset_cards"],"subscription":sub});
    if let Some(k) = key {
        sqlx::query("INSERT INTO reset_card_replays(key_hash,fingerprint,expires_us,response) VALUES(?,?,?,?)").bind(k).bind(fp).bind(us+DAY_US).bind(data.to_string()).execute(db).await?;
    }
    Ok((data, false))
}

async fn apply(db: &mut SqliteConnection, uid: &str, id: &str, now: i64) -> Result<()> {
    if id.trim().is_empty() {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "RESET_CARD_INVALID_INPUT",
            "invalid reset card request",
        ));
    }
    let (owner,gid,status,expires,deleted)=sqlx::query_as::<_,(String,String,String,i64,bool)>("SELECT user_id,group_id,status,expires_at_us,deleted_at IS NOT NULL FROM user_subscriptions WHERE id=?").bind(id).fetch_optional(&mut *db).await?.ok_or(Error::Rejected(StatusCode::NOT_FOUND,"SUBSCRIPTION_NOT_FOUND","subscription not found"))?;
    if owner != uid {
        return Err(FORBIDDEN);
    }
    if deleted || status != "active" || expires <= now {
        return Err(Error::Rejected(
            StatusCode::FORBIDDEN,
            "SUBSCRIPTION_INACTIVE",
            "subscription is not active",
        ));
    }
    require_weekly_group(db, &gid).await?;
    let (card,user,group)=sqlx::query_as::<_,(String,String,String)>("SELECT id,user_id,group_id FROM subscription_reset_cards WHERE subscription_id=? AND status='available' AND expires_us>? ORDER BY expires_us,issued_us,id LIMIT 1").bind(id).bind(now).fetch_optional(&mut *db).await?.ok_or(NO_CARD)?;
    if user != uid || group != gid {
        return Err(FORBIDDEN);
    }
    let n=sqlx::query("UPDATE subscription_reset_cards SET status='consumed',consumed_us=?1,updated_us=?1,consumed_by=?2 WHERE id=?3 AND status='available'").bind(now).bind(uid).bind(card).execute(&mut *db).await?.rows_affected();
    if n != 1 {
        return Err(Error::Storage);
    }
    reset_week(db, id, uid, now).await
}

pub(super) async fn require_weekly_group(db: &mut SqliteConnection, gid: &str) -> Result<()> {
    let config: String = sqlx::query_scalar(
        "SELECT config FROM groups WHERE id=? AND deleted_at IS NULL AND status IN ('','active')",
    )
    .bind(gid)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(FORBIDDEN)?;
    let config: Value = serde_json::from_str(&config).map_err(|_| Error::Storage)?;
    let limit = match &config["weekly_limit_usd"] {
        Value::Null => 0,
        Value::Number(n) => {
            crate::groups::point_units(n.as_str(), 8).map_err(|_| Error::Storage)?
        }
        _ => return Err(Error::Storage),
    };
    if limit <= 0 {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "WEEKLY_LIMIT_NOT_CONFIGURED",
            "subscription group has no weekly limit configured",
        ));
    }
    Ok(())
}

pub(super) async fn reset_week(
    db: &mut SqliteConnection,
    id: &str,
    uid: &str,
    now: i64,
) -> Result<()> {
    let n=sqlx::query("UPDATE user_subscriptions SET weekly_usage='0',weekly_window_start_us=?1,updated_at_us=?1 WHERE id=?2 AND user_id=?3").bind(now).bind(id).bind(uid).execute(db).await?.rows_affected();
    if n != 1 {
        return Err(Error::Storage);
    }
    Ok(())
}
