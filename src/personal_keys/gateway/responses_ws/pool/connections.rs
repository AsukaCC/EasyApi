//! Physical sockets remain counted from reservation to eviction, including idle time.
use super::super::{
    Ingress, Result, Selection,
    paid::Anchor,
    wire::{Remote, missing_connection, pool_busy},
};
mod history;
mod prewarm;
use futures_util::{SinkExt, StreamExt};
use history::ResponseHistory;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::{
    sync::{oneshot, watch},
    time::{Instant, timeout},
};
use tokio_tungstenite::tungstenite::Message;

const MAX_AGE: Duration = Duration::from_secs(3600);
type Handoff = oneshot::Sender<(Remote, Slot)>;

#[derive(PartialEq, Eq)]
struct Binding {
    key_id: String,
    group: Option<String>,
    billing_group: Option<String>,
    credentials: Vec<u8>,
    parent_credential: Option<(String, Vec<u8>)>,
    endpoint: reqwest::Url,
    headers: axum::http::HeaderMap,
    proxy: Option<(String, Vec<u8>)>,
}

// Settled context belongs to the physical socket that produced the response.
pub(in super::super) struct Continuation {
    slot_id: u64,
    pub(in super::super) account: String,
    binding: Arc<Binding>,
    expires: Instant,
    pub(in super::super) anchor: Anchor,
    mapped: String,
    channel: Option<String>,
    forwarded: Option<String>,
}

impl Continuation {
    pub(in super::super) fn billing_group(&self) -> Option<&str> {
        self.binding.billing_group.as_deref()
    }

    pub(in super::super) fn accepts(&self, route: &Selection) -> bool {
        let account = &route.account;
        self.account == account.id
            && self.binding.credentials == account.credential_tag
            && self.binding.parent_credential == account.parent_credential
            && self.binding.endpoint == account.destination.url
            && self.binding.headers == account.overrides
            && self.binding.proxy.as_ref().map(|(id, tag)| (id, tag))
                == account.proxy.as_ref().map(|proxy| (&proxy.id, &proxy.tag))
            && self.billing_group() == route.billing_group.as_deref()
            && self.mapped == route.account.model
            && self.channel == route.channel_model
            && self.forwarded == route.forwarded_model
    }
}

struct Idle {
    slot_id: u64,
    spare: bool,
    binding: Arc<Binding>,
    take: oneshot::Sender<Handoff>,
}

#[derive(Default)]
struct AccountPool {
    slots: usize,
    open: usize,
    warm: prewarm::WarmState,
    idle: Vec<Idle>,
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct State {
    accounts: HashMap<String, AccountPool>,
    reserved: usize,
    open: usize,
    next_id: u64,
    history: ResponseHistory,
}

#[derive(Clone, Default)]
pub(in super::super) struct Connections(Arc<Mutex<State>>);

pub(in super::super) struct Slot {
    pool: Weak<Mutex<State>>,
    account: String,
    id: u64,
    binding: Arc<Binding>,
    expires: Instant,
    open: bool,
    max_idle: usize,
}

struct Request<'a> {
    account: &'a str,
    binding: Arc<Binding>,
    capacity: usize,
    dedicated: bool,
    max_idle: usize,
    queue_limit: usize,
}

enum Acquire {
    Dial(Slot),
    Reuse(oneshot::Sender<Handoff>),
    Wait(watch::Receiver<()>),
    Busy,
    Missing,
}

impl Connections {
    pub(super) fn open(&self) -> usize {
        self.0.lock().unwrap().open
    }

    pub(in super::super) fn continuation(
        &self,
        ingress: &Ingress,
        response: &str,
    ) -> Option<Arc<Continuation>> {
        let state = self.0.lock().unwrap();
        state
            .history
            .lookup(
                response,
                &ingress.key,
                ingress.group.as_deref(),
                Instant::now(),
            )
            .cloned()
    }

    pub(in super::super) async fn acquire(
        &self,
        route: &Selection,
        ingress: &Ingress,
        continuation: Option<&Arc<Continuation>>,
        limits: &crate::gemini_config::OpenAiWs,
        global: usize,
    ) -> Result<(Slot, Option<Remote>)> {
        let account = &route.account;
        let binding = Arc::new(Binding {
            billing_group: route.billing_group.clone(),
            key_id: ingress.key.clone(),
            group: ingress.group.clone(),
            credentials: account.credential_tag.clone(),
            parent_credential: account.parent_credential.clone(),
            endpoint: account.destination.url.clone(),
            headers: account.overrides.clone(),
            proxy: account
                .proxy
                .as_ref()
                .map(|p| (p.id.clone(), p.tag.clone())),
        });
        let request = Request {
            account: &account.id,
            binding,
            capacity: limits.account_capacity(account.concurrency, account.oauth.is_some()),
            dedicated: account.ws_mode == crate::gemini_config::WsMode::Dedicated,
            max_idle: limits.max_idle_per_account,
            queue_limit: limits.queue_limit_per_conn,
        };
        loop {
            let action = self.reserve(&request, global, continuation);
            match action {
                Acquire::Busy => return Err(pool_busy()),
                Acquire::Missing => return Err(missing_connection()),
                Acquire::Dial(slot) => return Ok((slot, None)),
                Acquire::Wait(mut changes) => {
                    if let Some(head) = continuation {
                        let _ = tokio::time::timeout_at(head.expires, changes.changed())
                            .await
                            .map_err(|_| missing_connection())?;
                    } else {
                        let _ = changes.changed().await;
                    }
                }
                Acquire::Reuse(take) => {
                    let (send, receive) = oneshot::channel();
                    if take.send(send).is_ok()
                        && let Ok((remote, slot)) = receive.await
                    {
                        if continuation
                            .is_some_and(|head| !self.0.lock().unwrap().history.current(head))
                        {
                            return Err(missing_connection());
                        }
                        return Ok((slot, Some(remote)));
                    }
                }
            }
        }
    }
    fn new_slot(
        &self,
        state: &mut State,
        account: &str,
        binding: Arc<Binding>,
        max_idle: usize,
    ) -> Slot {
        state
            .accounts
            .get_mut(account)
            .expect("live account pool")
            .slots += 1;
        state.reserved += 1;
        state.next_id = state.next_id.wrapping_add(1);
        Slot {
            pool: Arc::downgrade(&self.0),
            account: account.to_owned(),
            id: state.next_id,
            expires: Instant::now() + MAX_AGE,
            binding,
            open: false,
            max_idle,
        }
    }

    fn reserve(
        &self,
        request: &Request<'_>,
        global: usize,
        continuation: Option<&Arc<Continuation>>,
    ) -> Acquire {
        if request.capacity == 0 {
            return Acquire::Busy;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(head) = continuation {
            if head.account != request.account
                || head.binding != request.binding
                || request.dedicated
                || !state.history.current(head)
            {
                return Acquire::Missing;
            }
            let pool = state
                .accounts
                .get_mut(request.account)
                .expect("live response binding");
            if let Some(index) = pool
                .idle
                .iter()
                .position(|idle| idle.slot_id == head.slot_id)
            {
                let idle = pool.idle.swap_remove(index);
                pool_changed(&state, request.account);
                return Acquire::Reuse(idle.take);
            }
            return if pool.changed.receiver_count() >= request.queue_limit {
                Acquire::Busy
            } else {
                Acquire::Wait(pool.changed.subscribe())
            };
        }
        let reserved = state.reserved;
        if let Some(pool) = state.accounts.get_mut(request.account)
            && (pool.slots >= request.capacity || reserved >= global)
            && pool.idle.is_empty()
            && pool
                .warm
                .cancel_incompatible(&request.binding, request.dedicated)
        {
            return Acquire::Wait(pool.changed.subscribe());
        }
        // A spare handshake must yield its instance slot to a real request.
        if reserved >= global
            && state.accounts.get(request.account).is_none_or(|pool| {
                pool.slots < request.capacity
                    && !pool
                        .idle
                        .iter()
                        .any(|i| !request.dedicated && i.binding == request.binding)
            })
        {
            if let Some(changes) = prewarm::reclaim(&mut state, request.account) {
                return Acquire::Wait(changes);
            }
            if !state.accounts.contains_key(request.account) {
                return Acquire::Busy;
            }
        }
        let pool = state.accounts.entry(request.account.into()).or_default();
        let compatible = pool
            .idle
            .iter()
            .rposition(|idle| idle.binding == request.binding);
        if let Some(index) =
            compatible.filter(|_| !request.dedicated && pool.slots <= request.capacity)
        {
            let idle = pool.idle.swap_remove(index);
            pool_changed(&state, request.account);
            Acquire::Reuse(idle.take)
        } else if pool.slots < request.capacity && reserved < global {
            Acquire::Dial(self.new_slot(
                &mut state,
                request.account,
                request.binding.clone(),
                if request.dedicated {
                    0
                } else {
                    request.max_idle
                },
            ))
        } else if !pool.idle.is_empty() {
            // Closing the channel retires this incompatible (or dedicated-mode) socket.
            let changes = pool.changed.subscribe();
            pool.idle.remove(0);
            Acquire::Wait(changes)
        } else if pool.slots < request.capacity
            || request.dedicated
            || pool.changed.receiver_count() >= pool.slots.saturating_mul(request.queue_limit)
        {
            Acquire::Busy
        } else {
            Acquire::Wait(pool.changed.subscribe())
        }
    }
}

fn pool_changed(state: &State, account: &str) {
    state.accounts[account].changed.send_replace(());
}

impl Slot {
    pub(in super::super) fn owns(&self, head: &Continuation) -> bool {
        self.id == head.slot_id
    }
    pub(in super::super) fn remember(&self, anchor: &Anchor, route: &Selection, ttl: Duration) {
        if self.max_idle == 0 {
            return;
        }
        let Some(state) = self.pool.upgrade() else {
            return;
        };
        let head = Continuation {
            slot_id: self.id,
            account: self.account.clone(),
            binding: self.binding.clone(),
            expires: Instant::now()
                .checked_add(ttl)
                .unwrap_or(self.expires)
                .min(self.expires),
            anchor: anchor.clone(),
            mapped: route.account.model.clone(),
            channel: route.channel_model.clone(),
            forwarded: route.forwarded_model.clone(),
        };
        let mut state = state.lock().unwrap();
        state.history.insert(Arc::new(head));
        pool_changed(&state, &self.account);
    }
    pub(in super::super) fn connected(&mut self) {
        if let Some(state) = self.pool.upgrade() {
            let mut state = state.lock().unwrap();
            state.open += 1;
            let pool = state.accounts.get_mut(&self.account).expect("live slot");
            pool.open += 1;
            pool.warm.connected();
            pool.changed.send_replace(());
        }
        self.open = true;
    }
    pub(in super::super) fn within(&self, capacity: usize) -> bool {
        self.pool
            .upgrade()
            .is_some_and(|state| state.lock().unwrap().accounts[&self.account].slots <= capacity)
    }
    pub(in super::super) fn park(self, remote: Remote) {
        self.park_inner(remote, None)
    }
    fn park_inner(mut self, mut remote: Remote, batch: Option<&watch::Receiver<()>>) {
        let (take, mut request) = oneshot::channel();
        {
            let Some(state) = self.pool.upgrade() else {
                return;
            };
            let mut state = state.lock().unwrap();
            let pool = state.accounts.get_mut(&self.account).expect("live slot");
            if batch.is_some_and(|cancel| cancel.has_changed().is_err())
                || self.expires <= Instant::now()
            {
                return;
            }
            if batch.is_some() {
                // Count and publish a completed spare under the same lock, so
                // foreground callers never see a fully reserved but unusable pool.
                pool.warm.spare_connected();
            }
            if batch.is_none()
                && pool.idle.len() >= self.max_idle
                && let Some(index) = pool.idle.iter().position(|i| i.spare)
            {
                pool.idle.swap_remove(index);
            }
            if pool.idle.len() >= self.max_idle {
                return;
            }
            pool.idle.push(Idle {
                slot_id: self.id,
                spare: batch.is_some(),
                binding: self.binding.clone(),
                take,
            });
            pool.changed.send_replace(());
            if !self.open {
                pool.open += 1;
                state.open += 1;
                self.open = true;
            }
        }
        tokio::spawn(async move {
            let parked_at = Instant::now();
            let expiry = tokio::time::sleep_until(self.expires);
            tokio::pin!(expiry);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut expiry => return,
                    frame = remote.next() => match frame {
                        Some(Ok(Message::Ping(_))) => {
                            if !matches!(timeout(Duration::from_secs(2), remote.flush()).await, Ok(Ok(()))) { return; }
                        }
                        Some(Ok(Message::Pong(_))) => (),
                        // Unsolicited data or a closed transport must never reach the next client.
                        _ => return,
                    },
                    receiver = &mut request => {
                        if let Ok(receiver) = receiver {
                            if parked_at.elapsed() >= Duration::from_secs(90) && !healthy(&mut remote).await { return; }
                            let _ = receiver.send((remote, self));
                        }
                        return;
                    }
                }
            }
        });
    }
}

// A peer can disappear silently while idle. Probe before handing an older socket to a caller.
async fn healthy(remote: &mut Remote) -> bool {
    let challenge = uuid::Uuid::new_v4().as_bytes().to_vec();
    timeout(Duration::from_secs(2), async {
        if remote
            .send(Message::Ping(challenge.clone().into()))
            .await
            .is_err()
        {
            return false;
        }
        loop {
            match remote.next().await {
                Some(Ok(Message::Pong(payload))) if payload.as_ref() == challenge => return true,
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => (),
                _ => return false,
            }
        }
    })
    .await
    .unwrap_or(false)
}

impl Drop for Slot {
    fn drop(&mut self) {
        let Some(state) = self.pool.upgrade() else {
            return;
        };
        let mut state = state.lock().unwrap();
        state.history.remove_slot(self.id);
        state.reserved -= 1;
        state.open -= usize::from(self.open);
        let pool = state.accounts.get_mut(&self.account).expect("live slot");
        pool.slots -= 1;
        pool.open -= usize::from(self.open);
        pool.idle.retain(|idle| idle.slot_id != self.id);
        pool.changed.send_replace(());
        if pool.slots == 0 {
            state.accounts.remove(&self.account);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saturated_account_wakes_on_release_and_cancelled_waiters_free_their_place() {
        let pool = Connections::default();
        let request = Request {
            account: "one",
            binding: Arc::new(Binding {
                key_id: "fixture".into(),
                group: None,
                billing_group: None,
                credentials: vec![1],
                parent_credential: None,
                endpoint: "https://example.invalid".parse().unwrap(),
                headers: Default::default(),
                proxy: None,
            }),
            capacity: 1,
            dedicated: false,
            max_idle: 1,
            queue_limit: 1,
        };
        let Acquire::Dial(mut first) = pool.reserve(&request, 2, None) else {
            panic!("expected first slot")
        };
        first.connected();
        let Acquire::Wait(cancelled) = pool.reserve(&request, 2, None) else {
            panic!("expected queue")
        };
        assert!(matches!(pool.reserve(&request, 2, None), Acquire::Busy));
        drop(cancelled);
        let Acquire::Wait(mut waiting) = pool.reserve(&request, 2, None) else {
            panic!("expected released queue place")
        };
        assert_eq!(pool.open(), 1);
        drop(first);
        let _ = timeout(Duration::from_secs(1), waiting.changed())
            .await
            .expect("released slot must wake waiter");
        assert_eq!(pool.open(), 0);
        let Acquire::Dial(mut replacement) = pool.reserve(&request, 2, None) else {
            panic!("expected replacement slot")
        };
        assert!(matches!(
            pool.reserve(
                &Request {
                    dedicated: true,
                    ..request
                },
                2,
                None
            ),
            Acquire::Busy
        ));

        // A foreground request for a different account can reclaim the only
        // instance slot while the first account has an unused spare handshake.
        replacement.connected();
        let (take, retire) = oneshot::channel();
        pool.0
            .lock()
            .unwrap()
            .accounts
            .get_mut("one")
            .unwrap()
            .idle
            .push(Idle {
                slot_id: replacement.id,
                spare: true,
                binding: replacement.binding.clone(),
                take,
            });
        let other = Request {
            account: "two",
            binding: replacement.binding.clone(),
            capacity: 1,
            dedicated: false,
            max_idle: 1,
            queue_limit: 1,
        };
        let Acquire::Wait(mut release) = pool.reserve(&other, 1, None) else {
            panic!("foreground demand must reclaim the spare");
        };
        assert!(retire.await.is_err());
        drop(replacement);
        release.changed().await.unwrap();
        assert!(matches!(pool.reserve(&other, 1, None), Acquire::Dial(_)));
    }
}
