use super::{Error, Result};
use serde::Deserialize;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Request {
    updates: Vec<Option<Item>>,
}

#[derive(Deserialize)]
struct Item {
    id: Option<String>,
    sort_order: Option<i64>,
}

impl Request {
    pub(super) fn ranks(self) -> Result<BTreeMap<String, i64>> {
        if self.updates.is_empty() {
            return Err(Error::BadSort);
        }
        // Go deduplicates literal IDs before PostgreSQL compares them as UUIDs.
        let mut raw = BTreeMap::new();
        for item in self.updates.into_iter().flatten() {
            if let Some(id) = item.id.filter(|s| !s.is_empty()) {
                raw.insert(id, item.sort_order.unwrap_or_default());
            }
        }
        let count = raw.len();
        let mut ranks = BTreeMap::new();
        for (id, rank) in raw {
            ranks.insert(super::storage_uuid(&id).ok_or(Error::SortStorage)?, rank);
        }
        if ranks.len() != count {
            return Err(Error::GroupNotFound);
        }
        Ok(ranks)
    }
}

pub(super) async fn apply(db: &mut SqliteConnection, ranks: &BTreeMap<String, i64>) -> Result<()> {
    if ranks.is_empty() {
        return Ok(());
    }
    let batch = serde_json::to_string(ranks)?;
    let present: i64 = sqlx::query_scalar("SELECT count(*) FROM json_each(?) j JOIN managed_groups g ON g.id=j.key WHERE g.deleted_at IS NULL")
        .bind(&batch).fetch_one(&mut *db).await?;
    if present as usize != ranks.len() {
        return Err(Error::GroupNotFound);
    }
    // Source column is INT4, whereas JSON binding into SQLite would also accept INT8.
    if ranks.values().any(|v| i32::try_from(*v).is_err()) {
        return Err(Error::SortStorage);
    }
    let changed = sqlx::query("UPDATE groups SET sort_order=j.value FROM json_each(?) j WHERE groups.id=j.key AND groups.deleted_at IS NULL")
        .bind(&batch).execute(&mut *db).await?.rows_affected();
    if changed != ranks.len() as u64 {
        return Err(Error::GroupNotFound);
    }
    sqlx::query(
        "INSERT INTO group_scheduler_events(group_id,event_type,dedup_key)
         SELECT key,'group_changed',key FROM json_each(?) WHERE true
         ON CONFLICT(dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    )
    .bind(batch)
    .execute(db)
    .await?;
    Ok(())
}
