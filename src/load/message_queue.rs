//! Account-scoped admission leases in the single gateway process.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::watch,
    time::{Instant, sleep, sleep_until},
};
use uuid::Uuid;

const HISTORY: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
pub(crate) struct Queues(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    accounts: HashMap<String, Entry>,
    worker: bool,
    last_prune: Option<Instant>,
}

struct Entry {
    owner: Option<(Uuid, Instant)>,
    completed: Option<Instant>,
    changed: watch::Sender<()>,
}

impl State {
    fn prune(&mut self, now: Instant) {
        self.accounts.retain(|_, e| {
            e.owner.is_some_and(|(_, expiry)| expiry > now)
                || e.completed.is_some_and(|t| now - t < HISTORY)
        });
        self.last_prune = Some(now);
    }
}

pub(crate) struct Lease {
    queues: Queues,
    account: String,
    owner: Uuid,
}

impl Lease {
    pub(crate) fn release(&self) {
        let mut state = self.queues.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = state.accounts.get_mut(&self.account)
            && let Some((owner, expiry)) = entry.owner
            && owner == self.owner
        {
            let now = Instant::now();
            entry.owner = None;
            if expiry > now {
                entry.completed = Some(now);
            }
            entry.changed.send_replace(());
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.release();
    }
}

impl Queues {
    fn cleanup(&self, state: &mut State, interval: Duration, now: Instant) {
        if interval.is_zero() {
            // With the periodic worker disabled, expire cold entries on demand.
            if state.last_prune.is_none_or(|t| now - t >= HISTORY) {
                state.prune(now);
            }
        } else if !state.worker {
            state.worker = true;
            let weak = Arc::downgrade(&self.0);
            tokio::spawn(async move {
                loop {
                    sleep(interval).await;
                    let Some(state) = weak.upgrade() else { break };
                    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                    state.prune(Instant::now());
                    if state.accounts.is_empty() {
                        state.worker = false;
                        break;
                    }
                }
            });
        }
    }

    pub(crate) async fn acquire(
        &self,
        account: &str,
        ttl: Duration,
        cleanup: Duration,
    ) -> (Lease, Option<Instant>) {
        loop {
            let (mut changed, expiry) = {
                let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                self.cleanup(&mut state, cleanup, now);
                let entry = state
                    .accounts
                    .entry(account.into())
                    .or_insert_with(|| Entry {
                        owner: None,
                        completed: None,
                        changed: watch::channel(()).0,
                    });
                if let Some((_, expiry)) = entry.owner.filter(|(_, expiry)| *expiry > now) {
                    (entry.changed.subscribe(), expiry)
                } else {
                    let owner = Uuid::new_v4();
                    entry.owner = Some((owner, now + ttl));
                    return (
                        Lease {
                            queues: self.clone(),
                            account: account.into(),
                            owner,
                        },
                        entry.completed.filter(|t| now - *t < HISTORY),
                    );
                }
            };
            tokio::select! {
                _ = changed.changed() => {},
                _ = sleep_until(expiry) => {},
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::timeout;
    #[tokio::test(start_paused = true)]
    async fn expired_owner_cannot_release_replacement_or_block_another_account() {
        let queues = Queues::default();
        let ttl = Duration::from_secs(10);
        let acquire = |account| queues.acquire(account, ttl, Duration::ZERO);
        let (old, previous) = acquire("one").await;
        assert!(previous.is_none());
        let before = Instant::now();
        let (independent, _) = acquire("two").await;
        assert_eq!(Instant::now(), before);
        drop(independent);
        let (new, previous) = acquire("one").await;
        assert!(Instant::now() >= before + ttl);
        assert!(previous.is_none());
        drop(old);
        assert!(
            timeout(Duration::from_secs(1), acquire("one"))
                .await
                .is_err()
        );
        drop(new);
        let released = Instant::now();
        let (_, previous) = acquire("one").await;
        assert_eq!(previous, Some(released));
    }
}
