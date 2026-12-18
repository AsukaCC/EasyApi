use super::Query;
use crate::user_directory::snapshot::Snapshots;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::Mutex as AsyncMutex;

pub(super) type Key = [u8; 32];
#[derive(Default)]
pub(super) struct QueryCache {
    pub(super) results: Snapshots,
    loads: Mutex<HashMap<Key, Weak<AsyncMutex<()>>>>,
}

impl QueryCache {
    pub(super) fn load_lock(&self, key: Key) -> Arc<AsyncMutex<()>> {
        let mut loads = self.loads.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = loads.get(&key).and_then(Weak::upgrade) {
            return existing;
        }
        loads.retain(|_, lock| lock.strong_count() > 0);
        let lock = Arc::new(AsyncMutex::new(()));
        loads.insert(key, Arc::downgrade(&lock));
        lock
    }
}

pub(super) fn filter_key(q: &Query) -> Key {
    let f = &q.f;
    // The fixed upstream uses UTC RFC3339 seconds even for a rolling range ending at now.
    let second = |t: Option<i64>| t.map(|us| us.div_euclid(1_000_000));
    let fields = json!([
        second(f.start),
        second(f.end),
        q.role,
        q.owner,
        f.key,
        q.account,
        f.group,
        f.model,
        f.mode,
        f.kind,
        f.stream,
        f.compaction,
        f.billing,
        q.mismatch,
    ]);
    Sha256::digest(fields.to_string().as_bytes()).into()
}
