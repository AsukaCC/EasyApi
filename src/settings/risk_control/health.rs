use super::{
    config::Config,
    profile::{key_hash, mask},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, SystemTime},
};

#[derive(Default)]
pub(super) struct Health(Mutex<Registry>);
#[derive(Default)]
struct Registry {
    by_hash: HashMap<String, Entry>,
    cursor: usize,
}
#[derive(Default)]
struct Entry {
    sync_active: u64,
    sync_total: u64,
    sync_success: u64,
    sync_latency: u64,
    failures: u64,
    successes: u64,
    error: String,
    checked: Option<DateTime<Utc>>,
    frozen: Option<DateTime<Utc>>,
    latency: u64,
    http: u16,
}
impl Entry {
    fn frozen(&self, now: DateTime<Utc>) -> bool {
        self.frozen.is_some_and(|until| until > now)
    }
}
pub(super) struct Call<'a> {
    health: &'a Health,
    hash: String,
}
impl Call<'_> {
    pub(super) fn finish(self, ok: bool, elapsed: Duration) {
        let mut r = self.health.0.lock().unwrap();
        let e = r.by_hash.get_mut(&self.hash).expect("active call");
        e.sync_total += 1;
        e.sync_success += u64::from(ok);
        e.sync_latency += elapsed.as_millis() as u64;
    }
}
impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.health
            .0
            .lock()
            .unwrap()
            .by_hash
            .get_mut(&self.hash)
            .expect("active call")
            .sync_active -= 1;
    }
}
impl Health {
    pub(super) fn enter(&self, engine: &str, key: &str) -> Call<'_> {
        let hash = key_hash(engine, key);
        self.0
            .lock()
            .unwrap()
            .by_hash
            .entry(hash.clone())
            .or_default()
            .sync_active += 1;
        Call { health: self, hash }
    }
    pub(super) fn next(&self, engine: &str, keys: &[String]) -> Option<usize> {
        let now = DateTime::from(SystemTime::now());
        let mut r = self.0.lock().unwrap();
        for _ in keys {
            let i = r.cursor % keys.len();
            r.cursor = r.cursor.wrapping_add(1);
            if !r
                .by_hash
                .get(&key_hash(engine, &keys[i]))
                .is_some_and(|e| e.frozen(now))
            {
                return Some(i);
            }
        }
        None
    }
    pub(super) fn record(
        &self,
        engine: &str,
        key: &str,
        http: u16,
        error: Option<&str>,
        elapsed: Duration,
    ) {
        let now = DateTime::<Utc>::from(SystemTime::now());
        let mut r = self.0.lock().unwrap();
        let e = r.by_hash.entry(key_hash(engine, key)).or_default();
        e.latency = elapsed.as_millis() as u64;
        e.http = http;
        e.checked = Some(now);
        if let Some(error) = error {
            e.error = error.into();
            let secs = match http {
                0 | 400 => 0,
                401 | 403 => 600,
                429 | 529 => 60,
                _ => 10,
            };
            if secs != 0 {
                e.failures += 1;
                e.frozen = Some(now + chrono::Duration::seconds(secs));
            }
        } else {
            e.failures = 0;
            e.successes += 1;
            e.error.clear();
            e.frozen = None;
        }
    }
    pub(super) fn status(&self, engine: &str, key: &str, index: usize, configured: bool) -> Value {
        let hash = key_hash(engine, key);
        let reg = self.0.lock().unwrap();
        let empty = Entry::default();
        let e = reg.by_hash.get(&hash).unwrap_or(&empty);
        let frozen = e.frozen(DateTime::from(SystemTime::now()));
        let label = if frozen {
            "frozen"
        } else if !e.error.is_empty() {
            "error"
        } else if e.checked.is_some() {
            "ok"
        } else {
            "unknown"
        };
        let mut view = json!({"index":index,"key_hash":hash,"masked":mask(key),"status":label,"failure_count":e.failures,"success_count":e.successes,
            "last_error":e.error,"last_latency_ms":e.latency,"last_http_status":e.http,"last_tested":e.checked.is_some(),"configured":configured});
        if let Some(at) = e.checked {
            view["last_checked_at"] = json!(at);
        }
        if frozen {
            view["frozen_until"] = json!(e.frozen);
        }
        view
    }
    pub(super) fn add_status(&self, cfg: &Config, view: &mut Value) {
        let mut keys = vec![];
        let mut loads = vec![];
        let mut available = 0;
        let (mut active, mut total) = (0, 0);
        for (index, key) in cfg.profiles[&cfg.engine].keys.iter().enumerate() {
            let status = self.status(&cfg.engine, key, index, true);
            available += usize::from(status["status"] != "frozen");
            // Manual probes affect key health but are excluded from synchronous gateway load.
            let r = self.0.lock().unwrap();
            let empty = Entry::default();
            let e = r.by_hash.get(&key_hash(&cfg.engine, key)).unwrap_or(&empty);
            active += e.sync_active;
            total += e.sync_total;
            loads.push(json!({"index":index,"key_hash":status["key_hash"],"masked":status["masked"],"status":status["status"],
                "active":e.sync_active,"total":e.sync_total,"success":e.sync_success,"errors":e.sync_total-e.sync_success,"avg_latency_ms":e.sync_latency.checked_div(e.sync_total).unwrap_or(0),"last_latency_ms":status["last_latency_ms"],"last_http_status":status["last_http_status"]}));
            keys.push(status);
        }
        view["engine"] = json!(cfg.engine);
        view["api_key_statuses"] = json!(keys);
        view["pre_block_api_key_loads"] = json!(loads);
        view["pre_block_api_key_available_count"] = json!(available);
        view["pre_block_api_key_active"] = json!(active);
        view["pre_block_api_key_total_calls"] = json!(total);
    }
}
