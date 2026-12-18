//! Short-lived, per-router batch responses. Resident keys are fixed-size regardless of page size.
use axum::{
    body::Bytes,
    http::header,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(30);
const MAX_ENTRIES: usize = 128;
const MAX_BYTES: usize = 4 * 1024 * 1024;
type Key = [u8; 32];
pub(crate) fn key(day: i64, ids: &[String]) -> Key {
    let mut hash = Sha256::new();
    hash.update(day.to_be_bytes());
    for id in ids {
        hash.update((id.len() as u64).to_be_bytes());
        hash.update(id.as_bytes());
    }
    hash.finalize().into()
}

struct Entry {
    key: Key,
    until: Instant,
    bytes: Bytes,
}
#[derive(Clone, Default)]
pub(crate) struct Snapshots(Arc<Mutex<VecDeque<Entry>>>);
impl Snapshots {
    pub(crate) fn get(&self, key: Key, now: Instant) -> Option<Bytes> {
        self.0
            .lock()
            .ok()?
            .iter()
            .find(|e| e.key == key && now <= e.until)
            .map(|e| e.bytes.clone())
    }
    pub(crate) fn insert(&self, key: Key, bytes: Bytes, now: Instant) {
        self.insert_for(key, bytes, now, TTL);
    }
    pub(crate) fn insert_for(&self, key: Key, bytes: Bytes, now: Instant, ttl: Duration) {
        if bytes.len() > MAX_BYTES {
            return;
        }
        let Ok(mut entries) = self.0.lock() else {
            return;
        };
        entries.retain(|e| now <= e.until && e.key != key);
        let mut size: usize = entries.iter().map(|e| e.bytes.len()).sum();
        while entries.len() >= MAX_ENTRIES || size + bytes.len() > MAX_BYTES {
            if let Some(old) = entries.pop_front() {
                size -= old.bytes.len();
            }
        }
        entries.push_back(Entry {
            key,
            until: now + ttl,
            bytes,
        });
    }
}
pub(crate) fn response(bytes: Bytes, status: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE.as_str(), "application/json"),
            (header::CACHE_CONTROL.as_str(), "private, no-store"),
            ("x-snapshot-cache", status),
        ],
        bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_day_rollover_and_budgets_do_not_change_results() {
        let cache = Snapshots::default();
        let ids = vec!["a".to_string(), "bc".to_string()];
        let first = key(1, &ids);
        let now = Instant::now();
        let ranking = key(0, &ids);
        cache.insert_for(
            ranking,
            Bytes::from_static(b"ranking"),
            now,
            Duration::from_secs(300),
        );
        assert!(cache.get(ranking, now + Duration::from_secs(299)).is_some());
        assert!(cache.get(ranking, now + Duration::from_secs(301)).is_none());
        cache.insert(first, Bytes::from_static(b"ok"), now);
        assert!(cache.get(first, now + TTL).is_some());
        assert!(
            cache
                .get(first, now + TTL + Duration::from_nanos(1))
                .is_none()
        );
        assert!(cache.get(key(2, &ids), now).is_none());
        assert_ne!(first, key(1, &["ab".into(), "c".into()]));
        for day in 2..=(MAX_ENTRIES as i64 + 1) {
            cache.insert(key(day, &ids), Bytes::from_static(b"one"), now);
        }
        assert!(cache.get(first, now).is_none());
        cache.insert(first, Bytes::from(vec![0; MAX_BYTES]), now);
        assert_eq!(cache.0.lock().unwrap().len(), 1);
        cache.insert(key(2, &ids), Bytes::from(vec![0; MAX_BYTES + 1]), now);
        assert!(cache.get(key(2, &ids), now).is_none());
        assert!(cache.get(first, now).is_some());
    }
}
