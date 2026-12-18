use crate::Store;
use chrono::{DateTime, Utc};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

type Entries = HashMap<(String, String), i64>;

#[derive(Clone, Default)]
pub(crate) struct Pending(Arc<Mutex<Entries>>);
impl Pending {
    pub(crate) fn record(&self, id: &str, group: &str) {
        if group.is_empty() {
            return;
        }
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp_micros();
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry((id.into(), group.into()))
            .and_modify(|t| *t = (*t).max(now))
            .or_insert(now);
    }
}

impl Store {
    pub async fn flush_ollama_activity(&self) -> Result<(), sqlx::Error> {
        let pending = &self.2.ollama_activity.0;
        // Leave entries pending until commit, including when shutdown cancels a flush.
        let batch: Vec<_> = pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(key, time)| (key.clone(), *time))
            .collect();
        for page in batch.chunks(128) {
            let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
            for ((id, group), time) in page {
                sqlx::query("UPDATE upstream_account_data SET last_used_us=?1 WHERE account_id=?2 AND ollama_usage_group=?3
                    AND (last_used_us IS NULL OR last_used_us<?1) AND EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE id=?2 AND deleted_at IS NULL)")
                    .bind(time).bind(id).bind(group).execute(&mut *tx).await?;
            }
            tx.commit().await?;
            let mut entries = pending.lock().unwrap_or_else(|e| e.into_inner());
            for (key, time) in page {
                if entries.get(key) == Some(time) {
                    entries.remove(key);
                }
            }
        }
        Ok(())
    }
}
pub(super) async fn run(store: &Store) {
    let mut ticks = tokio::time::interval(Duration::from_secs(10));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if store.flush_ollama_activity().await.is_err() {
            eprintln!("Account activity flush deferred");
        }
    }
}
