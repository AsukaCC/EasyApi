use super::{Fault, Record, Store, corrupt};
use crate::settings::smtp;
use axum::http::StatusCode;
use chrono::DateTime;
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;

fn aad(id: &str) -> String {
    format!("backup-record/{id}")
}
pub(super) fn decode(store: &Store, id: &str, blob: &[u8]) -> Result<Record, Fault> {
    let bytes = smtp::open_setting(store, aad(id).as_bytes(), blob).map_err(|_| corrupt())?;
    let record: Record = serde_json::from_slice(&bytes).map_err(|_| corrupt())?;
    if record.id != id {
        return Err(corrupt());
    }
    Ok(record)
}
pub(super) async fn get(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Record, Fault> {
    let blob: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM backup_records WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Fault::ProxyFailure(
            StatusCode::NOT_FOUND,
            "BACKUP_NOT_FOUND",
            "backup record not found",
        ))?;
    decode(store, id, &blob)
}
pub(super) async fn list(store: &Store, db: &mut SqliteConnection) -> Result<Vec<Record>, Fault> {
    let mut rows =
        sqlx::query_as::<_, (String, Vec<u8>)>("SELECT id,envelope FROM backup_records").fetch(db);
    let mut records = Vec::new();
    while let Some((id, blob)) = rows.try_next().await? {
        let record = decode(store, &id, &blob)?;
        let stamp = DateTime::parse_from_rfc3339(&record.started_at).ok();
        records.push((stamp, record));
    }
    records.sort_by(|(a, left), (b, right)| {
        if let (Some(a), Some(b)) = (a, b)
            && a != b
        {
            return b.cmp(a);
        }
        right
            .started_at
            .cmp(&left.started_at)
            .then_with(|| right.id.cmp(&left.id))
    });
    Ok(records.into_iter().map(|(_, record)| record).collect())
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    /// Import only fields in the upstream metadata contract. Object contents and credentials belong elsewhere.
    pub async fn import_backup_record(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> anyhow::Result<()> {
        let record = parse_source(raw)?;
        let blob =
            envelope(self, &record).map_err(|_| anyhow::anyhow!("cannot encrypt backup record"))?;
        let saved: Vec<u8> = sqlx::query_scalar(
            "INSERT INTO backup_records(id,envelope) VALUES(?,?) RETURNING envelope",
        )
        .bind(&record.id)
        .bind(blob)
        .fetch_one(db)
        .await?;
        let read = decode(self, &record.id, &saved)
            .map_err(|_| anyhow::anyhow!("cannot read back backup record"))?;
        anyhow::ensure!(read == record, "backup record readback mismatch");
        Ok(())
    }
    pub fn project_backup_record(
        raw: &[u8],
    ) -> anyhow::Result<(String, zeroize::Zeroizing<String>)> {
        let record = parse_source(raw)?;
        let data = zeroize::Zeroizing::new(serde_json::to_string(&record)?);
        Ok((record.id, data))
    }
}
#[cfg(feature = "legacy-postgres")]
fn parse_source(raw: &[u8]) -> anyhow::Result<Record> {
    use serde_json::Value;
    let invalid = || anyhow::anyhow!("invalid source backup record");
    let mut value: Value = serde_json::from_slice(raw).map_err(|_| invalid())?;
    let obj = value.as_object_mut().ok_or_else(invalid)?;
    // Go unmarshals null scalar fields to their zero values.
    obj.retain(|_, v| !v.is_null());
    if let Some(parts) = obj.get_mut("parts").and_then(Value::as_array_mut) {
        for part in parts {
            part.as_object_mut()
                .ok_or_else(invalid)?
                .retain(|_, v| !v.is_null());
        }
    }
    if let Some(archive) = obj.get_mut("monthly_archive") {
        archive
            .as_object_mut()
            .ok_or_else(invalid)?
            .retain(|_, v| !v.is_null());
    }
    let record: Record = serde_json::from_value(value).map_err(|_| invalid())?;
    anyhow::ensure!(!record.id.is_empty(), "backup record has no ID");
    Ok(record)
}

pub(super) fn envelope(store: &Store, record: &Record) -> Result<Vec<u8>, Fault> {
    let json = zeroize::Zeroizing::new(serde_json::to_string(record).map_err(|_| Fault::Storage)?);
    smtp::seal_setting(store, aad(&record.id).as_bytes(), &json).map_err(|_| Fault::Storage)
}

pub(super) async fn update(
    store: &Store,
    db: &mut SqliteConnection,
    record: &Record,
) -> Result<(), Fault> {
    let result = sqlx::query("UPDATE backup_records SET envelope=? WHERE id=? AND EXISTS (SELECT 1 FROM backup_creation WHERE record_id=backup_records.id)")
        .bind(envelope(store, record)?).bind(&record.id).execute(db).await?;
    if result.rows_affected() != 1 {
        return Err(Fault::Storage);
    }
    Ok(())
}
