//! Inspect durable queued jobs even after a process restart or an account import.
use super::state::{self, Account};
use crate::{
    Store,
    accounts::{Error, Result},
    personal_keys::{self, fingerprint::selected},
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::time::{Duration as StdDuration, Instant};

pub(in crate::accounts::fingerprint) fn queued_at(snapshot: &Value) -> Option<i64> {
    if snapshot["status"] != "queued" {
        return None;
    }
    Some(
        snapshot["started_at"]
            .as_str()?
            .parse::<DateTime<Utc>>()
            .ok()?
            .timestamp_micros(),
    )
}

#[derive(sqlx::FromRow)]
struct Entry {
    account_id: String,
    fingerprint_queued_us: i64,
}

struct Decision {
    job: String,
    status: &'static str,
    reason: &'static str,
}

async fn decision(
    db: &mut SqliteConnection,
    store: &Store,
    entry: &Entry,
    account: &Account,
    snapshot: &Value,
    now: DateTime<Utc>,
) -> Result<Option<Decision>> {
    if queued_at(snapshot) != Some(entry.fingerprint_queued_us) {
        return Ok(None);
    }
    let job = snapshot["id"].as_str().ok_or(Error::Storage)?;
    let (status, reason) = if !state::leased(snapshot, now)? {
        ("skipped", "queue_expired")
    } else {
        match account.reason(store, &entry.account_id, now) {
            Some("account_busy") => return Ok(None),
            Some(reason) => ("skipped", reason),
            None if snapshot["sampling_mode"] == "single_conversation"
                && snapshot["protocol"].as_str().unwrap_or_default().is_empty()
                && snapshot["api_key_id"]
                    .as_str()
                    .unwrap_or_default()
                    .is_empty() =>
            {
                ("failed", "billing_failed")
            }
            None => {
                if snapshot["protocol"].as_str().unwrap_or_default().is_empty() {
                    return Ok(None);
                }
                let owner = snapshot["user_id"].as_str().unwrap_or_default();
                let key = snapshot["api_key_id"].as_str().unwrap_or_default();
                match selected(db, owner, &entry.account_id, key, now).await {
                    Ok(_) => return Ok(None),
                    Err(personal_keys::Error::Contract(400 | 403 | 404, _, _)) => {
                        ("failed", "preparation_failed")
                    }
                    Err(_) => return Err(Error::Storage),
                }
            }
        }
    };
    Ok(Some(Decision {
        job: job.to_owned(),
        status,
        reason,
    }))
}

async fn process(store: &Store, entry: &Entry, workers: &mut Workers) -> Result<()> {
    // Most checks leave a job queued. Reserve the writer only when publishing a terminal state.
    let mut read = store.0.begin().await?;
    let now = super::now();
    let account = Account::load(&mut read, store, &entry.account_id, now).await?;
    let snapshot = account.current();
    let observed = decision(&mut read, store, entry, &account, &snapshot, now).await?;
    read.commit().await?;
    let Some(observed) = observed else {
        if account.can_sample()
            && queued_at(&snapshot) == Some(entry.fingerprint_queued_us)
            && account.reason(store, &entry.account_id, now).is_none()
            && let Some(id) = snapshot["id"].as_str()
            && let Ok(slot) = workers.slots.clone().try_acquire_owned()
            && let Some(job) =
                super::sampler::claim(store, &entry.account_id, id, workers.zone).await?
        {
            let slots = workers.slots.clone();
            workers.tasks.spawn(job.run(slots, slot));
        }
        return Ok(());
    };

    finish_if_current(store, entry, &observed.job).await
}

async fn finish_if_current(store: &Store, entry: &Entry, observed_job: &str) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let now = super::now();
    let account = Account::load(&mut tx, store, &entry.account_id, now).await?;
    let mut raw = account.current();
    if raw["id"].as_str() != Some(observed_job) {
        return Ok(());
    }
    let Some(current) = decision(&mut tx, store, entry, &account, &raw, now).await? else {
        return Ok(());
    };
    raw["status"] = current.status.into();
    raw["error"] = current.reason.into();
    raw["finished_at"] = json!(now);
    raw["expires_at"] = json!(now + Duration::minutes(10));
    raw.as_object_mut()
        .ok_or(Error::Storage)?
        .remove("queue_reason");
    account
        .save(&mut tx, store, &entry.account_id, &raw, true)
        .await?;
    tx.commit().await?;
    Ok(())
}

struct Workers {
    tasks: tokio::task::JoinSet<Result<()>>,
    slots: std::sync::Arc<tokio::sync::Semaphore>,
    zone: chrono_tz::Tz,
}
impl Workers {
    fn new(zone: chrono_tz::Tz) -> Self {
        Self {
            tasks: Default::default(),
            slots: std::sync::Arc::new(tokio::sync::Semaphore::new(4)),
            zone,
        }
    }
}
const PAGE: i64 = 128;
async fn scan(store: &Store, cursor: &mut (i64, String), workers: &mut Workers) -> Result<()> {
    let rows: Vec<Entry> = sqlx::query_as(
        "SELECT d.account_id,d.fingerprint_queued_us FROM upstream_account_data d
         JOIN managed_upstream_accounts a ON a.id=d.account_id WHERE d.fingerprint_queued_us IS NOT NULL
         AND (d.fingerprint_queued_us,d.account_id)>(?,?) AND a.deleted_at IS NULL
         ORDER BY d.fingerprint_queued_us,d.account_id LIMIT ?",
    )
    .bind(cursor.0)
    .bind(&cursor.1)
    .bind(PAGE)
    .fetch_all(&store.0)
    .await?;
    let last = rows.len() < PAGE as usize;
    let mut failed = false;
    for entry in rows {
        if let Err(e) = process(store, &entry, workers).await
            && !matches!(e, Error::AccountNotFound)
        {
            failed = true;
        }
        *cursor = (entry.fingerprint_queued_us, entry.account_id);
    }
    if last {
        *cursor = (i64::MIN, String::new());
    }
    if failed {
        return Err(Error::Storage);
    }
    Ok(())
}

pub(in crate::accounts) async fn run(store: &Store, zone: chrono_tz::Tz) {
    let mut workers = Workers::new(zone);
    let mut cursor = (i64::MIN, String::new());
    let mut tick = tokio::time::interval(StdDuration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        while let Some(result) = workers.tasks.try_join_next() {
            if !matches!(result, Ok(Ok(()))) {
                store.log_warning(
                    "account.model_fingerprint",
                    "Fingerprint worker interrupted",
                );
            }
        }
        let started = Instant::now();
        loop {
            if scan(store, &mut cursor, &mut workers).await.is_err() {
                store.log_warning(
                    "account.model_fingerprint",
                    "Fingerprint queue inspection deferred",
                );
                break;
            }
            if cursor.1.is_empty() || started.elapsed() >= StdDuration::from_secs(30) {
                break;
            }
            tokio::task::yield_now().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::{
        crypto,
        fingerprint::{repo, retention},
    };
    #[tokio::test]
    async fn restarted_queue_reconciles_expired_import_without_reopening_cancelled_job() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("queue.sqlite")).await.unwrap();
        let now = super::super::now();
        let mut ids = Vec::new();
        let cases = [
            ("queued", false, -1),
            ("cancelled", false, -1),
            ("queued", false, 60),
            ("queued", true, 60),
            ("queued", true, 60),
        ];
        for (i, (status, schedulable, minutes)) in cases.into_iter().enumerate() {
            let id = uuid::Uuid::now_v7().to_string();
            let job = uuid::Uuid::new_v4().to_string();
            let mut data = json!({"future_export_field":true,"credentials":{},
                "extra":{"model_fingerprint":{"id":job,"status":status,"model":"fixture",
                "sampling_mode":"independent","started_at":now-Duration::days(1),
                "expires_at":now+Duration::minutes(minutes),"queue_reason":"account_busy","protocol":"chat"}}
            });
            if i == 4 {
                let run = &mut data["extra"]["model_fingerprint"];
                run["sampling_mode"] = "single_conversation".into();
                run.as_object_mut().unwrap().remove("protocol");
            }
            let blob = crypto::seal_bytes(&store.1, &id, &serde_json::to_vec(&data).unwrap())
                .ok()
                .unwrap();
            sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','openai','oauth')")
                .bind(&id).execute(&store.0).await.unwrap();
            sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,schedulable) VALUES(?,?,randomblob(32),'queue',?,1,1,10000,1,?)")
                .bind(&id).bind(blob).bind(i as i64).bind(schedulable).execute(&store.0).await.unwrap();
            ids.push(id);
        }
        retention::prune(&store, now).await.ok().unwrap();
        let entry = Entry {
            account_id: ids[0].clone(),
            fingerprint_queued_us: (now - Duration::days(1)).timestamp_micros(),
        };
        finish_if_current(&store, &entry, "replaced-job")
            .await
            .ok()
            .unwrap();
        let before: i64 = sqlx::query_scalar("SELECT count(*) FROM model_fingerprint_runs")
            .fetch_one(&store.0)
            .await
            .unwrap();
        assert_eq!(before, 0);
        let mut c1 = (i64::MIN, String::new());
        let mut c2 = c1.clone();
        let (mut w1, mut w2) = (Workers::new(chrono_tz::UTC), Workers::new(chrono_tz::UTC));
        let (a, b) = tokio::join!(
            scan(&store, &mut c1, &mut w1),
            scan(&store, &mut c2, &mut w2)
        );
        assert!(a.is_ok() && b.is_ok());
        let mut db = store.0.acquire().await.unwrap();
        let (count, runs) = repo::history(&mut db, &store, &ids[0], 1, 10, now)
            .await
            .ok()
            .unwrap();
        assert_eq!(count, 0);
        assert!(runs.is_empty());
        let (queued, blob): (Option<i64>, Vec<u8>) = sqlx::query_as(
            "SELECT fingerprint_queued_us,envelope FROM upstream_account_data WHERE account_id=?",
        )
        .bind(&ids[0])
        .fetch_one(&mut *db)
        .await
        .unwrap();
        assert!(queued.is_none());
        let data: Value = crypto::open_json(&store.1, &ids[0], &blob).ok().unwrap();
        assert_eq!(data["future_export_field"], true);
        assert_eq!(data["extra"]["model_fingerprint"]["status"], "skipped");
        assert_eq!(data["extra"]["model_fingerprint"]["error"], "queue_expired");
        let latest = repo::latest(&mut db, &store, &ids[1], now)
            .await
            .ok()
            .unwrap();
        assert_eq!(json!(latest)["status"], "cancelled");
        assert_eq!(
            repo::history(&mut db, &store, &ids[1], 1, 10, now)
                .await
                .ok()
                .unwrap()
                .0,
            0
        );
        for (i, status, error) in [
            (2, "skipped", "account_unavailable"),
            (3, "failed", "preparation_failed"),
            (4, "failed", "billing_failed"),
        ] {
            let latest = repo::latest(&mut db, &store, &ids[i], now)
                .await
                .ok()
                .unwrap();
            let saved = json!(latest);
            assert_eq!(saved["status"], status);
            assert_eq!(saved["error"], error);
            let (count, rows) = repo::history(&mut db, &store, &ids[i], 1, 10, now)
                .await
                .ok()
                .unwrap();
            if status == "skipped" {
                assert_eq!(count, 0);
                assert!(rows.is_empty());
            } else {
                assert_eq!(count, 1);
                assert_eq!(json!(rows)[0], saved);
            }
        }
    }
}
