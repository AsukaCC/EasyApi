use super::{NIL, Store, normalize};
use crate::settings::ops::jobs::now_us;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::{IpAddr, Ipv4Addr},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, oneshot};
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout_at};
use uuid::Uuid;

const CAPACITY: usize = 8192;
const MAX_PENDING: usize = 4;

#[derive(Clone, Eq, PartialEq, Hash)]
struct Dimension {
    reason: &'static str,
    route: &'static str,
    protocol: &'static str,
    ip: IpAddr,
    principal: Option<(String, String)>,
}
impl Dimension {
    fn overflow() -> Self {
        Self {
            reason: "other",
            route: "other",
            protocol: "other",
            ip: Ipv4Addr::UNSPECIFIED.into(),
            principal: None,
        }
    }
}
#[derive(Clone, Copy)]
struct Delta {
    first: i64,
    last: i64,
    count: i64,
}
impl Delta {
    fn add(&mut self, now: i64) {
        self.last = self.last.max(now);
        self.first = self.first.min(now);
        self.count += 1;
    }
}
struct Batch {
    bucket: i64,
    rows: Vec<(Dimension, Delta)>,
    count: u64,
}
#[derive(Default)]
struct State {
    started: bool,
    accepting: bool,
    bucket: i64,
    current: HashMap<Dimension, Delta>,
    overflow: Option<Delta>,
    pending: VecDeque<Arc<Batch>>,
    overflowed: u64,
    dropped: u64,
    flushed: u64,
    failures: u64,
    failed: bool,
}
impl State {
    fn snapshot(&mut self, rotate: bool) {
        let mut rows = Vec::new();
        for (key, item) in &mut self.current {
            if item.count > 0 {
                rows.push((key.clone(), *item));
                item.count = 0;
            }
        }
        if let Some(item) = &mut self.overflow
            && item.count > 0
        {
            rows.push((Dimension::overflow(), *item));
            item.count = 0;
        }
        if rotate {
            self.current.clear();
            self.overflow = None;
        }
        if rows.is_empty() {
            return;
        }
        let count = rows.iter().map(|(_, d)| d.count as u64).sum();
        if self.pending.len() == MAX_PENDING {
            self.dropped += count;
        } else {
            self.pending.push_back(Arc::new(Batch {
                bucket: self.bucket,
                rows,
                count,
            }));
        }
    }
}

#[derive(Default)]
pub(crate) struct Runtime {
    state: Mutex<State>,
    wake: Notify,
}
impl Runtime {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn record(
        &self,
        reason: &'static str,
        path: &str,
        ip: Option<IpAddr>,
        principal: Option<(&str, &str)>,
    ) {
        let (route, protocol) = route(path);
        let key = Dimension {
            reason,
            route,
            protocol,
            ip: normalize(ip.unwrap_or_else(|| Ipv4Addr::UNSPECIFIED.into())),
            principal: principal.map(|(u, k)| (u.to_owned(), k.to_owned())),
        };
        let mut s = self.lock();
        if !s.accepting {
            return;
        }
        let now = now_us();
        let bucket = now.div_euclid(60_000_000) * 60_000_000;
        if s.bucket != bucket {
            s.snapshot(true);
            s.bucket = bucket;
            self.wake.notify_one();
        }
        if let Some(item) = s.current.get_mut(&key) {
            item.add(now);
            return;
        }
        let fresh = Delta {
            first: now,
            last: now,
            count: 0,
        };
        if s.current.len() < CAPACITY - 1 {
            s.current.entry(key).or_insert(fresh).add(now);
        } else {
            s.overflowed += 1;
            s.overflow.get_or_insert(fresh).add(now);
        }
    }
    pub(super) fn health(&self) -> Value {
        let s = self.lock();
        let mut data = json!({"cardinality":s.current.len()+usize::from(s.overflow.is_some()),"capacity":CAPACITY,
            "pending_batches":s.pending.len(),"pending_rows":s.pending.iter().map(|batch|batch.rows.len()).sum::<usize>(),
            "overflowed_count":s.overflowed,"dropped_count":s.dropped,"flushed_request_count":s.flushed,
            "flush_failure_count":s.failures,"accepting":s.accepting});
        if s.failed {
            data["last_error"] = json!("ingress rejection batch write failed");
        }
        data
    }
    async fn flush(&self, store: &Store) {
        loop {
            let batch = self.lock().pending.front().cloned();
            let Some(batch) = batch else {
                return;
            };
            let result = write(store, &batch).await;
            let mut state = self.lock();
            state.failed = result.is_err();
            let Ok(written) = result else {
                state.failures += 1;
                return;
            };
            state.pending.pop_front();
            state.flushed += written;
            state.dropped += batch.count - written;
        }
    }
}

fn route(path: &str) -> (&'static str, &'static str) {
    let path = path.trim();
    let lower;
    let path = if path.bytes().any(|c| c.is_ascii_uppercase()) {
        lower = path.to_ascii_lowercase();
        &lower
    } else {
        path
    };
    if path.starts_with("/backend-api/codex") {
        return ("codex", "openai");
    }
    for (part, family, protocol) in [
        ("/messages", "messages", "anthropic"),
        ("/responses", "responses", "openai"),
        ("/chat/completions", "chat_completions", "openai"),
        ("/images", "images", "openai"),
        ("/videos", "videos", "openai"),
        ("/embeddings", "embeddings", "openai"),
        ("/models", "models", "openai"),
    ] {
        if path.contains(part) {
            return (family, protocol);
        }
    }
    ("other", "gateway")
}

async fn write(store: &Store, batch: &Batch) -> Result<u64, sqlx::Error> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let timeout = |_| sqlx::Error::Protocol("batch deadline exceeded".into());
    let mut tx = timeout_at(deadline, store.0.begin_with("BEGIN IMMEDIATE"))
        .await
        .map_err(timeout)??;
    // A queued rejection must not restore personal data after a concurrent account purge.
    let principals: HashSet<_> = batch
        .rows
        .iter()
        .filter_map(|(k, _)| k.principal.as_ref().map(|(u, _)| u.as_str()))
        .filter(|&u| u != NIL)
        .collect();
    let users: HashSet<String> = if principals.is_empty() {
        HashSet::new()
    } else {
        timeout_at(
            deadline,
            sqlx::query_scalar(
                "SELECT value FROM json_each(?) WHERE EXISTS(SELECT 1 FROM users WHERE id=value)",
            )
            .bind(json!(principals).to_string())
            .fetch_all(&mut *tx),
        )
        .await
        .map_err(timeout)??
        .into_iter()
        .collect()
    };
    let rows: Vec<_> = batch
        .rows
        .iter()
        .filter(|(k, _)| {
            k.principal
                .as_ref()
                .is_none_or(|(u, _)| u == NIL || users.contains(u))
        })
        .collect();
    let written = rows.iter().map(|(_, d)| d.count as u64).sum();
    let now = now_us();
    for chunk in rows.chunks(500) {
        let mut query = QueryBuilder::new(
            "INSERT INTO ops_ingress_reject_aggregates(id,bucket_us,reject_reason,route_family,protocol,client_ip,user_id,api_key_id,request_count,first_us,last_us,created_us,updated_us) ",
        );
        query.push_values(chunk, |mut row, (key, item)| {
            let (user, api) = key
                .principal
                .as_ref()
                .map_or((NIL, NIL), |(u, k)| (u.as_str(), k.as_str()));
            row.push_bind(Uuid::now_v7().to_string())
                .push_bind(batch.bucket)
                .push_bind(key.reason)
                .push_bind(key.route)
                .push_bind(key.protocol)
                .push_bind(key.ip.to_string())
                .push_bind(user)
                .push_bind(api)
                .push_bind(item.count)
                .push_bind(item.first)
                .push_bind(item.last)
                .push_bind(now)
                .push_bind(now);
        });
        query.push(" ON CONFLICT(bucket_us,reject_reason,route_family,protocol,client_ip,user_id,api_key_id) DO UPDATE SET
            request_count=request_count+excluded.request_count,first_us=min(first_us,excluded.first_us),
            last_us=max(last_us,excluded.last_us),updated_us=excluded.updated_us");
        timeout_at(deadline, query.build().execute(&mut *tx))
            .await
            .map_err(timeout)??;
    }
    // Always observe COMMIT. Timing out after SQLite commits could replay these deltas.
    tx.commit().await?;
    Ok(written)
}
impl Store {
    pub fn start_ingress_rejections(
        &self,
    ) -> anyhow::Result<(
        oneshot::Sender<()>,
        tokio::task::JoinHandle<anyhow::Result<()>>,
    )> {
        let (stop, mut stopped) = oneshot::channel();
        let store = self.clone();
        let runtime = self.2.ingress.clone();
        {
            let mut state = runtime.lock();
            anyhow::ensure!(!state.started, "ingress rejection worker already started");
            state.started = true;
            state.accepting = true;
        }
        let job = tokio::spawn(async move {
            let period = Duration::from_secs(5);
            let mut ticks = interval_at(Instant::now() + period, period);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {biased;
                    _=&mut stopped=>break,
                    _=ticks.tick()=>runtime.lock().snapshot(false),
                    _=runtime.wake.notified()=>(),
                }
                runtime.flush(&store).await;
            }
            runtime.lock().accepting = false;
            runtime.flush(&store).await;
            runtime.lock().snapshot(false);
            runtime.flush(&store).await;
            anyhow::ensure!(
                runtime.lock().pending.is_empty(),
                "ingress rejection flush incomplete"
            );
            Ok(())
        });
        Ok((stop, job))
    }
}
