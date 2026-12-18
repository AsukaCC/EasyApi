use super::policy::Policy;
use crate::Store;
use axum::extract::ws::Utf8Bytes;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::{Instant, MissedTickBehavior};

pub(super) struct Hub {
    pub(super) policy: Policy,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    count: usize,
    peers: HashMap<IpAddr, usize>,
    running: bool,
    idle_since: Option<Instant>,
    latest: Option<Utf8Bytes>,
}
pub(super) struct Slot {
    hub: Arc<Hub>,
    peer: Option<IpAddr>,
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut state = self.hub.state.lock().unwrap_or_else(|e| e.into_inner());
        state.count -= 1;
        if let Some(ip) = self.peer
            && let Some(n) = state.peers.get_mut(&ip)
        {
            *n -= 1;
            if *n == 0 {
                state.peers.remove(&ip);
            }
        }
        if state.count == 0 {
            state.idle_since = Some(Instant::now());
        }
    }
}
impl Hub {
    pub(super) fn new(policy: Policy) -> Self {
        Self {
            policy,
            state: Mutex::default(),
        }
    }
    pub(super) fn reserve(self: &Arc<Self>, peer: Option<IpAddr>) -> Option<Slot> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.count >= self.policy.total {
            return None;
        }
        let peer = peer.filter(|_| self.policy.per_ip > 0);
        if let Some(ip) = peer {
            let n = state.peers.entry(ip).or_default();
            if *n >= self.policy.per_ip {
                return None;
            }
            *n += 1;
        }
        state.count += 1;
        state.idle_since = None;
        Some(Slot {
            hub: self.clone(),
            peer,
        })
    }
    pub(super) fn start(self: &Arc<Self>, store: Store) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.running {
            return;
        }
        state.running = true;
        tokio::spawn(self.clone().refresh(store));
    }
    pub(super) fn latest(&self) -> Option<Utf8Bytes> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest
            .clone()
    }
    async fn refresh(self: Arc<Self>, store: Store) {
        let mut ticks = tokio::time::interval(Duration::from_secs(5));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            ticks.tick().await;
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.count == 0
                    && state
                        .idle_since
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs(30))
                {
                    state.running = false;
                    state.latest = None;
                    return;
                }
            }
            match tokio::time::timeout(Duration::from_secs(10), snapshot(&store)).await {
                Ok(Ok(Some(value))) => {
                    self.state.lock().unwrap_or_else(|e| e.into_inner()).latest = Some(value)
                }
                Ok(Ok(None)) => (),
                _ => store.log_warning(
                    "handler.admin.ops_ws",
                    "Failed to refresh realtime request counts",
                ),
            }
        }
    }
}
async fn snapshot(store: &Store) -> Result<Option<Utf8Bytes>, crate::auth::Error> {
    let mut tx = store.0.begin().await?;
    if !super::super::monitoring(&mut tx).await? {
        return Ok(None);
    }
    let end = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let counts: Option<(i64, i64)> = sqlx::query_as(concat!(
        include_str!("../request_mode.sql"),
        include_str!("../request_scope.sql"),
        "SELECT (SELECT count(*) FROM usage)+(SELECT count(*) FROM errors WHERE status_code>=400),",
        "(SELECT coalesce(sum(tokens),0) FROM usage) FROM mode WHERE errors_ready"
    ))
    .bind(end.timestamp_micros() - 60_000_000)
    .bind(end.timestamp_micros())
    .bind("")
    .bind(None::<&str>)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let (requests, tokens) = counts.ok_or(crate::auth::Error::Unavailable)?;
    let per_second = |n: i64| (n as f64 / 60.0 * 10.).round() / 10.;
    let payload = serde_json::json!({
        "type": "qps_update",
        "timestamp": end.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "data": {
            "request_count": requests,
            "qps": per_second(requests),
            "tps": per_second(tokens)
        }
    });
    Ok(Some(payload.to_string().into()))
}
