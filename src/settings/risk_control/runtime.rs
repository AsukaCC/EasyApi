//! Per-instance moderation queue and request metrics. Workers exit when idle.
use super::{
    config::Policy,
    logs::{self, Event},
};
use crate::Store;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::Mutex, time::Duration};

#[derive(Default)]
pub(crate) struct Runtime {
    pub(super) health: super::health::Health,
    inner: Mutex<Queue>,
    drained: tokio::sync::Notify,
}
#[derive(Default)]
struct Queue {
    pending: VecDeque<Job>,
    checking: u64,
    sync_errors: u64,
    latency: u64,
    workers: usize,
    limit: usize,
    active: usize,
    enqueued: u64,
    dropped: u64,
    processed: u64,
    errors: u64,
    blocked: u64,
    allowed: u64,
    cleanup: Option<(DateTime<Utc>, u64, u64)>,
}
pub(super) enum Job {
    Record(Event),
    Observe(super::gateway::Audit),
}
pub(super) struct Check<'a>(&'a Runtime);
impl Drop for Check<'_> {
    fn drop(&mut self) {
        self.0.inner.lock().unwrap().checking -= 1;
    }
}
impl Runtime {
    pub(super) fn enter_preblock(&self) -> Check<'_> {
        self.inner.lock().unwrap().checking += 1;
        Check(self)
    }
    pub(super) fn decision(&self, action: &str, latency: u64) {
        let mut q = self.inner.lock().unwrap();
        q.latency += latency;
        match action {
            "block" => q.blocked += 1,
            "error" => q.sync_errors += 1,
            _ => q.allowed += 1,
        }
    }
    pub(super) fn enqueue(&self, store: &Store, event: Job, policy: &Policy) {
        let mut q = self.inner.lock().unwrap();
        if q.pending.len() >= policy.queue_size as usize {
            q.dropped += 1;
            return;
        }
        q.pending.push_back(event);
        q.enqueued += 1;
        Self::adjust_workers(store, &mut q, policy.worker_count as usize);
    }
    pub(super) fn configure(&self, store: &Store, policy: &Policy) {
        Self::adjust_workers(
            store,
            &mut self.inner.lock().unwrap(),
            policy.worker_count as usize,
        );
    }
    fn adjust_workers(store: &Store, q: &mut Queue, limit: usize) {
        q.limit = limit;
        let needed = (q.active + q.pending.len()).min(limit);
        while q.workers < needed {
            q.workers += 1;
            let store = store.clone();
            tokio::spawn(async move {
                Self::drain(store).await;
            });
        }
    }
    async fn drain(store: Store) {
        let rt = &store.17;
        loop {
            let event = {
                let mut q = rt.inner.lock().unwrap();
                if q.workers > q.limit || q.pending.is_empty() {
                    q.workers -= 1;
                    if q.workers == 0 {
                        rt.drained.notify_one();
                    }
                    return;
                }
                q.active += 1;
                q.pending.pop_front().expect("nonempty queue")
            };
            let result = tokio::time::timeout(Duration::from_secs(40), async {
                match event {
                    Job::Record(e) => logs::record_hit(&store, e).await.map(|_| true),
                    Job::Observe(a) => super::gateway::observe(&store, a).await,
                }
            })
            .await;
            let mut q = rt.inner.lock().unwrap();
            q.active -= 1;
            if matches!(result, Ok(Ok(false))) {
                continue;
            }
            q.processed += 1;
            if !matches!(result, Ok(Ok(true))) {
                q.errors += 1;
                drop(q);
                store.log_warning(
                    "content_moderation.record",
                    "Could not persist moderation event",
                );
            }
        }
    }
    pub(super) fn cleaned(&self, at: DateTime<Utc>, hits: u64, others: u64) {
        self.inner.lock().unwrap().cleanup = Some((at, hits, others));
    }
    pub(super) fn status(&self, policy: &Policy) -> Value {
        let q = self.inner.lock().unwrap();
        let active = q.active.min(policy.worker_count as usize);
        let checked = q.allowed + q.blocked + q.sync_errors;
        let mut status = json!({
            "enabled":policy.enabled,"mode":policy.mode,"max_workers":32,"worker_count":policy.worker_count,
            "active_workers":active,"idle_workers":policy.worker_count-active as i64,
            "queue_size":policy.queue_size,"queue_length":q.pending.len(),
            "queue_usage_percent":q.pending.len() as f64*100.0/policy.queue_size as f64,
            "enqueued":q.enqueued,"dropped":q.dropped,"processed":q.processed,"errors":q.errors,
            "pre_block_blocked":q.blocked,"pre_block_allowed":q.allowed,"pre_block_checked":checked,
            "pre_block_active":q.checking,"pre_block_errors":q.sync_errors,"pre_block_avg_latency_ms":q.latency.checked_div(checked).unwrap_or(0),
            "last_cleanup_deleted_hit":q.cleanup.map_or(0,|(_,hit,_)|hit),
            "last_cleanup_deleted_non_hit":q.cleanup.map_or(0,|(_,_,other)|other)
        });
        if let Some((at, _, _)) = q.cleanup {
            status["last_cleanup_at"] = json!(at);
        }
        status
    }
}
impl Store {
    pub async fn drain_moderation_events(&self) {
        while self.17.inner.lock().unwrap().workers != 0 {
            self.17.drained.notified().await;
        }
    }
}
