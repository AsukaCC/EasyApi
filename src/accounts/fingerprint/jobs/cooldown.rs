//! Account-wide attribution holds. The deadline admits one test, never normal traffic.
#[cfg(test)]
mod tests;
use super::{Options, state::Account};
use crate::{
    Store,
    accounts::{Error, Result, crypto, model_names},
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqliteConnection;

#[derive(Serialize, Deserialize)]
struct Retest {
    owner: String,
    options: Options,
}

fn context(id: &str) -> String {
    format!("model-fingerprint-retest/{id}")
}

fn model_name(raw: &str) -> String {
    let name = model_names::catalog_name(raw);
    let name = if name.starts_with("5.") || name.starts_with("6.") {
        format!("gpt-{name}")
    } else {
        name
    };
    model_names::codex_model(&name).to_owned()
}

fn trigger(snapshot: &Value) -> Option<&'static str> {
    match snapshot["status"].as_str()? {
        "failed" if snapshot["error"] == "timeout" => Some("timeout"),
        "completed" if snapshot["result"]["decision"] == "accept" => {
            // A ranking, a family, or a rejected guess is not a positive identification.
            let target = snapshot["model"].as_str()?.trim();
            let actual = snapshot["result"]["accepted_model"].as_str()?.trim();
            (!target.is_empty() && !actual.is_empty() && model_name(target) != model_name(actual))
                .then_some("mismatch")
        }
        _ => None,
    }
}

// Called under the same writer lock as publication of the live job and its history.
pub(super) async fn transition(
    db: &mut SqliteConnection,
    store: &Store,
    account: &str,
    raw: &Value,
    retest: Option<&str>,
) -> Result<()> {
    let is_retest = retest.is_some_and(|id| raw["id"] == id);
    if super::state::pending(raw) {
        if is_retest && raw["status"] == "running" {
            let expires = timestamp(raw, "expires_at")?;
            sqlx::query(
                "UPDATE upstream_account_data SET fingerprint_recheck_us=? WHERE account_id=?",
            )
            .bind(expires.timestamp_micros())
            .bind(account)
            .execute(db)
            .await?;
        }
        return Ok(());
    }
    if let Some(reason) = trigger(raw) {
        let text = |key: &str| raw[key].as_str().unwrap_or_default().to_owned();
        let retry = Retest {
            owner: super::super::operator(raw).to_owned(),
            options: Options {
                model_id: text("model"),
                protocol: text("protocol"),
                reasoning_effort: text("reasoning_effort"),
            },
        };
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(&retry).map_err(|_| Error::Storage)?);
        let saved = crypto::seal_bytes(&store.1, &context(account), &bytes)?;
        let until = timestamp(raw, "finished_at")? + Duration::hours(24);
        sqlx::query(
            "UPDATE upstream_account_data SET fingerprint_cooldown_until_us=?1,
            fingerprint_recheck_us=?1,fingerprint_cooldown_reason=?2,
            fingerprint_retest_id=NULL,fingerprint_retest_options=?3 WHERE account_id=?4",
        )
        .bind(until.timestamp_micros())
        .bind(reason)
        .bind(saved)
        .bind(account)
        .execute(db)
        .await?;
    } else if is_retest {
        super::super::schedule::skip_missed(db, store, account, timestamp(raw, "finished_at")?)
            .await?;
        sqlx::query(
            "UPDATE upstream_account_data SET fingerprint_cooldown_until_us=NULL,
            fingerprint_cooldown_reason=NULL,fingerprint_retest_id=NULL,
            fingerprint_retest_options=NULL,fingerprint_recheck_us=NULL WHERE account_id=?",
        )
        .bind(account)
        .execute(db)
        .await?;
    }
    Ok(())
}

fn timestamp(snapshot: &Value, key: &str) -> Result<DateTime<Utc>> {
    snapshot[key]
        .as_str()
        .and_then(|v| v.parse().ok())
        .ok_or(Error::Storage)
}

async fn enqueue(store: &Store, id: &str, at: DateTime<Utc>) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    // Recheck after taking the writer. A second scanner may have already queued the test.
    let Some(blob): Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT fingerprint_retest_options FROM upstream_account_data
         WHERE account_id=?1 AND fingerprint_cooldown_until_us<=?2 AND fingerprint_recheck_us<=?2",
    )
    .bind(id)
    .bind(at.timestamp_micros())
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(());
    };
    let retry: Retest = crypto::open_json(&store.1, &context(id), &blob)?;
    let authorized = super::super::authorized(&mut tx, &retry.owner).await?;
    // The worker rechecks the operator and target before each sample.
    let mut next = retry
        .options
        .snapshot(&retry.owner, None, None, at, false, false)
        .map_err(|_| Error::Storage)?;
    next["source"] = "cooldown".into();
    let job = next["id"].as_str().ok_or(Error::Storage)?;
    // A restart while a retest is in flight leaves its lease as the next wake-up.
    sqlx::query(
        "UPDATE upstream_account_data SET fingerprint_retest_id=?,fingerprint_recheck_us=?
                 WHERE account_id=?",
    )
    .bind(job)
    .bind(timestamp(&next, "expires_at")?.timestamp_micros())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let account = Account::load(&mut tx, store, id, at).await?;
    if !authorized || retry.options.validate_start_model().is_err() || !account.can_sample() {
        next["status"] = "failed".into();
        next["error"] = "preparation_failed".into();
        next["queue_reason"] = "".into();
        next["finished_at"] = serde_json::json!(at);
    }
    account.save(&mut tx, store, id, &next, true).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn scan(store: &Store, at: DateTime<Utc>) -> Result<()> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT d.account_id FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id
         WHERE d.fingerprint_recheck_us<=? AND a.deleted_at IS NULL
         ORDER BY d.fingerprint_recheck_us,d.account_id LIMIT 128",
    ).bind(at.timestamp_micros()).fetch_all(&store.0).await?;
    let mut failed = false;
    for id in ids {
        if let Err(err) = enqueue(store, &id, at).await
            && !matches!(err, Error::AccountNotFound)
        {
            failed = true;
        }
    }
    if failed { Err(Error::Storage) } else { Ok(()) }
}
