use super::snapshot::{RETENTION, Snapshot};
use crate::{
    Store,
    accounts::{Error, Result, crypto},
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(super) async fn latest(
    db: &mut SqliteConnection,
    store: &Store,
    account: &str,
    now: DateTime<Utc>,
) -> Result<Option<Snapshot>> {
    let envelope:Vec<u8>=sqlx::query_scalar("SELECT d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
        .bind(account).fetch_optional(db).await?.ok_or(Error::AccountNotFound)?;
    let fields = crypto::open(&store.1, account, &envelope)?;
    let raw = fields
        .extra
        .and_then(|mut e| e.remove("model_fingerprint"))
        .unwrap_or(Value::Null);
    Snapshot::visible(raw, now)
}

pub(super) fn context(id: &str) -> String {
    format!("model-fingerprint-run/{id}")
}
pub(super) async fn history(
    db: &mut SqliteConnection,
    store: &Store,
    account: &str,
    page: i64,
    size: i64,
    now: DateTime<Utc>,
) -> Result<(i64, Vec<Snapshot>)> {
    let cutoff = (now - RETENTION).timestamp_micros();
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM model_fingerprint_runs WHERE account_id=? AND started_us>?",
    )
    .bind(account)
    .bind(cutoff)
    .fetch_one(&mut *db)
    .await?;
    let offset = (page - 1).saturating_mul(size);
    let mut items = Vec::new();
    if offset < total {
        let rows:Vec<(String,Vec<u8>)>=sqlx::query_as("SELECT id,snapshot FROM model_fingerprint_runs WHERE account_id=? AND started_us>? ORDER BY started_us DESC,id DESC LIMIT ? OFFSET ?")
            .bind(account).bind(cutoff).bind(size).bind(offset).fetch_all(db).await?;
        for (id, blob) in rows {
            let raw = crypto::open_json(&store.1, &context(&id), &blob)?;
            if let Some(parsed) = Snapshot::visible(raw, now)? {
                items.push(parsed);
            }
        }
    }
    Ok((total, items))
}

pub(in crate::accounts) async fn prune(store: &Store, now: DateTime<Utc>) -> Result<()> {
    sqlx::query("DELETE FROM model_fingerprint_runs WHERE id IN (SELECT id FROM model_fingerprint_runs WHERE started_us<=? ORDER BY started_us LIMIT 1000)")
        .bind((now-RETENTION).timestamp_micros()).execute(&store.0).await?;
    super::retention::prune(store, now).await
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn validate_legacy_fingerprint(raw: &Value) -> anyhow::Result<()> {
        anyhow::ensure!(raw.is_object(), "invalid model fingerprint snapshot");
        Snapshot::visible(raw.clone(), super::now())
            .map_err(|_| anyhow::anyhow!("invalid model fingerprint snapshot"))?;
        Ok(())
    }

    pub async fn import_legacy_fingerprint(
        &self,
        db: &mut SqliteConnection,
        id: uuid::Uuid,
        old_account: uuid::Uuid,
        started_us: i64,
        raw: &Value,
    ) -> anyhow::Result<()> {
        let id = id.to_string();
        let account = old_account.to_string();
        let domain = context(&id);
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(raw)?);
        let sealed = crypto::seal_bytes(&self.1, &domain, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot seal model fingerprint snapshot"))?;
        let (saved_id, saved_account, saved_time, snapshot): (String, String, i64, Vec<u8>) =
            sqlx::query_as(
                "INSERT INTO model_fingerprint_runs(id,source_account_id,started_us,snapshot)
             VALUES(?,?,?,?) RETURNING id,source_account_id,started_us,snapshot",
            )
            .bind(&id)
            .bind(&account)
            .bind(started_us)
            .bind(sealed)
            .fetch_one(db)
            .await?;
        let saved: Value = crypto::open_json(&self.1, &domain, &snapshot)
            .map_err(|_| anyhow::anyhow!("cannot read back model fingerprint snapshot"))?;
        anyhow::ensure!(
            id == saved_id && account == saved_account && started_us == saved_time && &saved == raw,
            "model fingerprint history readback differs"
        );
        Ok(())
    }
}
