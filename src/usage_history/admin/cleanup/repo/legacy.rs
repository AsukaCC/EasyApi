use super::{CleanupFilters, Store, task};
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::{Row, SqliteConnection};
use uuid::Uuid;

#[derive(Deserialize)]
struct Source {
    id: Uuid,
    status: String,
    filters: CleanupFilters,
    created_by: Uuid,
    deleted_rows: i64,
    error_message: Option<String>,
    canceled_by: Option<Uuid>,
    canceled_at: Option<DateTime<Utc>>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl Source {
    fn parse(raw: &[u8]) -> Result<Self> {
        let task: Self = serde_json::from_slice(raw)
            .map_err(|_| anyhow::anyhow!("invalid source usage cleanup record"))?;
        ensure!(
            matches!(
                task.status.as_str(),
                "pending" | "running" | "succeeded" | "failed" | "canceled"
            ) && task.deleted_rows >= 0,
            "invalid source cleanup state"
        );
        Ok(task)
    }
}

impl Store {
    pub fn validate_legacy_usage_cleanup(raw: &[u8]) -> Result<()> {
        Source::parse(raw).map(|_| ())
    }

    pub async fn import_legacy_usage_cleanup(
        &self,
        db: &mut SqliteConnection,
        source: &str,
        raw: &[u8],
    ) -> Result<()> {
        let entry = Source::parse(raw)?;
        let id = entry.id.to_string();
        let filters = serde_json::to_string(&entry.filters)?;
        let envelope = entry
            .error_message
            .as_ref()
            .map(|msg| self.archive_seal(&format!("usage-cleanup/error/{id}"), msg.as_bytes()))
            .transpose()
            .map_err(|_| anyhow::anyhow!("cannot protect source cleanup error"))?;
        let row = sqlx::query("INSERT INTO usage_cleanup_tasks(id,source_id,status,filters,created_by,deleted_rows,error_envelope,canceled_by,canceled_us,started_us,finished_us,created_us,updated_us)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *")
            .bind(&id).bind(source).bind(&entry.status).bind(&filters).bind(entry.created_by.to_string()).bind(entry.deleted_rows).bind(envelope)
            .bind(entry.canceled_by.map(|v|v.to_string())).bind(entry.canceled_at.map(|v|v.timestamp_micros())).bind(entry.started_at.map(|v|v.timestamp_micros()))
            .bind(entry.finished_at.map(|v|v.timestamp_micros())).bind(entry.created_at.timestamp_micros()).bind(entry.updated_at.timestamp_micros()).fetch_one(db).await?;
        let saved =
            task(self, &row).map_err(|_| anyhow::anyhow!("cannot read back cleanup history"))?;
        let mut expected: serde_json::Value =
            serde_json::from_slice(raw).map_err(|_| anyhow::anyhow!("invalid cleanup metadata"))?;
        expected
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("invalid cleanup metadata"))?
            .retain(|_, v| !v.is_null());
        expected["filters"] = entry
            .filters
            .dto()
            .map_err(|_| anyhow::anyhow!("invalid cleanup filters"))?;
        // PostgreSQL emits the session offset while the API returns UTC instants.
        for (field, date) in [
            ("created_at", Some(entry.created_at)),
            ("updated_at", Some(entry.updated_at)),
            ("canceled_at", entry.canceled_at),
            ("started_at", entry.started_at),
            ("finished_at", entry.finished_at),
        ] {
            if let Some(date) = date {
                expected[field] = serde_json::json!(date);
            }
        }
        ensure!(
            saved == expected
                && row.try_get::<&str, _>("source_id")? == source
                && row.try_get::<&str, _>("filters")? == filters,
            "source cleanup task readback mismatch"
        );
        Ok(())
    }
}
