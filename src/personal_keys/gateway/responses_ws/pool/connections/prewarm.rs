//! Grow the native pool after an admitted request. Spare sockets carry no model frames.
use super::{AccountPool, Binding, Connections, Slot, State};
use crate::{
    gemini_config::OpenAiWs,
    personal_keys::gateway::{
        Gateway,
        responses_ws::{Selection, wire},
    },
};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{oneshot, watch},
    time::{Instant, timeout},
};

#[derive(Default)]
pub(super) struct WarmState {
    active: Option<Batch>,
    started: Option<Instant>,
    failures: usize,
    last_failure: Option<Instant>,
}

struct Batch {
    binding: Arc<Binding>,
    capacity: usize,
    dialing: bool,
    finished: oneshot::Receiver<()>,
    // Dropping the only sender cancels dialing and publishing this batch.
    _cancel: watch::Sender<()>,
}

impl WarmState {
    pub(super) fn connected(&mut self) {
        self.failures = 0;
        self.last_failure = None;
    }
    pub(super) fn spare_connected(&mut self) {
        self.active.as_mut().expect("current batch").dialing = false;
        self.connected();
    }
    pub(super) fn cancel_incompatible(&mut self, binding: &Binding, dedicated: bool) -> bool {
        if self
            .active
            .as_ref()
            .is_some_and(|job| job.dialing && (dedicated || *job.binding != *binding))
        {
            self.active.take();
            return true;
        }
        false
    }
}

fn needed(pool: &AccountPool, cfg: &OpenAiWs, capacity: usize) -> usize {
    let waiters = pool.changed.receiver_count();
    let demand = (pool.open - pool.idle.len()).saturating_add(waiters);
    let mut target = if demand <= 1 {
        demand
    } else {
        (demand as f64 / cfg.pool_target_utilization).ceil() as usize
    };
    if waiters > 0 {
        target = target.max(pool.open.saturating_add(1));
    }
    target
        .max(cfg.min_idle_per_account)
        .min(capacity)
        .saturating_sub(pool.slots)
        .min(cfg.max_idle_per_account.saturating_sub(pool.idle.len()))
}

pub(super) fn reclaim(state: &mut State, wanted: &str) -> Option<watch::Receiver<()>> {
    for (id, pool) in &mut state.accounts {
        if id != wanted
            && let Some(index) = pool.idle.iter().position(|s| s.spare)
        {
            let changes = pool.changed.subscribe();
            pool.warm.active.take();
            pool.idle.swap_remove(index);
            return Some(changes);
        }
    }
    for (id, pool) in &mut state.accounts {
        if id != wanted && pool.warm.active.as_ref().is_some_and(|job| job.dialing) {
            pool.warm.active.take();
            return Some(pool.changed.subscribe());
        }
    }
    None
}

impl Slot {
    pub(in crate::personal_keys::gateway::responses_ws) fn replenish(
        &self,
        g: &Gateway,
        route: &Arc<Selection>,
    ) {
        let Some(state) = self.pool.upgrade() else {
            return;
        };
        let sockets = Connections(state);
        let cfg = &g.store.8.openai_ws;
        let capacity =
            cfg.account_capacity(route.account.concurrency, route.account.oauth.is_some());
        let (previous, finished, mut cancel) = {
            let mut state = sockets.0.lock().unwrap();
            let available = g.ws.capacity.saturating_sub(state.reserved);
            let pool = state.accounts.get_mut(&self.account).expect("live slot");
            let previous = if pool.warm.active.as_ref().is_some_and(|job| {
                self.max_idle == 0 || job.binding != self.binding || job.capacity != capacity
            }) {
                pool.warm.active.take().map(|job| job.finished)
            } else {
                None
            };
            let count = needed(pool, cfg, capacity).min(available);
            let warm = &mut pool.warm;
            if (count == 0 && previous.is_none())
                || self.binding.credentials != route.account.credential_tag
                || self.binding.parent_credential != route.account.parent_credential
                || self.max_idle == 0
                || warm.active.is_some()
                || previous.is_none()
                    && warm.started.is_some_and(|at| {
                        at.elapsed() < Duration::from_millis(cfg.prewarm_cooldown_ms)
                    })
            {
                return;
            }
            if warm
                .last_failure
                .is_some_and(|at| at.elapsed() > Duration::from_secs(30))
            {
                warm.failures = 0;
            }
            if warm.failures >= 2 {
                return;
            }
            let (sender, cancel) = watch::channel(());
            let (finished, done) = oneshot::channel();
            warm.active = Some(Batch {
                binding: self.binding.clone(),
                capacity,
                dialing: false,
                finished: done,
                _cancel: sender,
            });
            warm.started = Some(Instant::now());
            (previous, finished, cancel)
        };
        let binding = self.binding.clone();
        let route = route.clone();
        let g = g.clone();
        tokio::spawn(async move {
            let account = &route.account;
            let cfg = &g.store.8.openai_ws;
            // The old handshake may still hold the last slot. Recompute demand
            // after it releases its reservation instead of losing the new target.
            if let Some(done) = previous {
                tokio::select! {
                    _ = cancel.changed() => return,
                    _ = done => (),
                }
            }
            let count = {
                let state = sockets.0.lock().unwrap();
                state
                    .accounts
                    .get(&account.id)
                    .map_or(0, |pool| needed(pool, cfg, capacity))
                    .min(g.ws.capacity.saturating_sub(state.reserved))
            };
            for _ in 0..count {
                let slot = {
                    let mut state = sockets.0.lock().unwrap();
                    if cancel.has_changed().is_err()
                        || state.reserved >= g.ws.capacity
                        || !state
                            .accounts
                            .get(&account.id)
                            .is_some_and(|pool| needed(pool, cfg, capacity) > 0)
                    {
                        break;
                    }
                    state
                        .accounts
                        .get_mut(&account.id)
                        .expect("live pool")
                        .warm
                        .active
                        .as_mut()
                        .expect("current batch")
                        .dialing = true;
                    sockets.new_slot(
                        &mut state,
                        &account.id,
                        binding.clone(),
                        cfg.max_idle_per_account,
                    )
                };
                let result = tokio::select! {
                    biased;
                    _ = cancel.changed() => break,
                    result = timeout(Duration::from_secs(cfg.dial_timeout_seconds.saturating_add(2)),
                        wire::dial(&g, account, false)) => result,
                };
                match result {
                    Ok(Ok(remote)) => slot.park_inner(remote, Some(&cancel)),
                    _ => {
                        let mut state = sockets.0.lock().unwrap();
                        if cancel.has_changed().is_err() {
                            break;
                        }
                        let warm =
                            &mut state.accounts.get_mut(&account.id).expect("live slot").warm;
                        warm.active.as_mut().expect("current batch").dialing = false;
                        warm.failures = warm.failures.saturating_add(1);
                        warm.last_failure = Some(Instant::now());
                        if warm.failures >= 2 {
                            break;
                        }
                    }
                }
            }
            let mut state = sockets.0.lock().unwrap();
            if cancel.has_changed().is_ok()
                && let Some(pool) = state.accounts.get_mut(&account.id)
            {
                pool.warm.active.take();
                pool.changed.send_replace(());
            }
            let _ = finished.send(());
        });
    }
}
