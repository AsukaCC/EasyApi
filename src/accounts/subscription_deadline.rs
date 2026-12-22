use super::{Error, Result, crypto, dto::Object};
use crate::auth::keys::Keys;
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::Value;
use sqlx::SqlitePool;

const MAX_TIMESTAMP: i64 = 253_402_300_799;

fn parse_expiry(value: &Value) -> Option<i64> {
    let seconds = if let Some(seconds) = value.as_i64() {
        seconds
    } else {
        let raw = value.as_str()?.trim();
        if let Ok(date) = DateTime::parse_from_rfc3339(raw) {
            date.timestamp()
        } else if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            date.and_hms_opt(0, 0, 0)?.and_utc().timestamp()
        } else {
            raw.parse().ok()?
        }
    };
    let seconds = if seconds > MAX_TIMESTAMP { seconds / 1000 } else { seconds };
    (1..=MAX_TIMESTAMP).contains(&seconds).then_some(seconds)
}

fn snapshot(credentials: &Object) -> Option<i64> {
    for key in ["subscription_expires_at", "chatgpt_subscription_active_until"] {
        if let Some(expiry) = credentials.get(key).and_then(parse_expiry) {
            return Some(expiry);
        }
    }
    ["id_token", "access_token"].iter().find_map(|key| {
        let token = credentials.get(*key)?.as_str()?;
        let claims = super::openai_claims::decode::<Value>(token)?;
        parse_expiry(&claims["https://api.openai.com/auth"]["chatgpt_subscription_active_until"])
    })
}

pub(super) fn initial(credentials: &Object, requested: Option<i64>) -> Result<Option<i64>> {
    match requested {
        Some(0) => Ok(None),
        Some(seconds @ 1..=MAX_TIMESTAMP) => Ok(Some(seconds)),
        Some(_) => Err(Error::Bad("Invalid subscription deadline")),
        None => Ok(snapshot(credentials)),
    }
}

// NULL is a final snapshot too. A later refresh must never populate an empty deadline.
pub(crate) async fn backfill(pool: &SqlitePool, keys: &Keys) -> std::result::Result<(), sqlx::Error> {
    let mut cursor = String::new();
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT account_id, envelope FROM upstream_account_data
             WHERE expires_at = -1 AND account_id > ? ORDER BY account_id LIMIT 32",
        )
        .bind(&cursor)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            tx.commit().await?;
            return Ok(());
        }
        for (id, envelope) in rows {
            if let Ok(fields) = crypto::open(keys, &id, &envelope) {
                let deadline = snapshot(&fields.credentials);
                sqlx::query("UPDATE upstream_account_data SET expires_at=? WHERE account_id=?")
                    .bind(deadline)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
            cursor = id;
        }
        tx.commit().await?;
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Renewal {
    previous: i64,
    days: Option<i64>,
    until: Option<i64>,
}

impl Renewal {
    pub(super) fn resolve(&self, current: Option<i64>) -> Result<i64> {
        if self.previous != current.unwrap_or_default() {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "SUBSCRIPTION_DEADLINE_CHANGED",
                "Subscription deadline changed. Reload the account before renewing.",
            ));
        }
        let now: DateTime<Utc> = std::time::SystemTime::now().into();
        let base = self.previous.max(now.timestamp());
        match (self.days, self.until) {
            (Some(30), None) if base <= MAX_TIMESTAMP - 30 * 86400 => Ok(base + 30 * 86400),
            (None, Some(until)) if until > base && until <= MAX_TIMESTAMP => Ok(until),
            _ => Err(Error::Bad("Invalid subscription renewal")),
        }
    }
}
