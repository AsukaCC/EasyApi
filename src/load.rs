pub(crate) mod message_queue;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;

#[derive(Clone, Copy)]
enum LiveOwner {
    User,
    Account,
}

fn ceiling(capacity: i64) -> i64 {
    if capacity > 0 { capacity } else { i64::MAX }
}

pub(crate) async fn remaining_user_slots(
    db: &mut sqlx::SqliteConnection,
    owner: &str,
    capacity: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<i64, sqlx::Error> {
    if capacity <= 0 {
        return Ok(i64::MAX);
    }
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT DISTINCT slot FROM live_concurrency_slots
         WHERE user_id=? AND until_ms>? LIMIT ?)",
    )
    .bind(owner)
    .bind(now.timestamp_millis())
    .bind(capacity)
    .fetch_one(db)
    .await?;
    Ok(capacity - active)
}

#[derive(Clone)]
pub(crate) struct Activity {
    pub(crate) message_queues: message_queue::Queues,
    pub(crate) system_logs: Arc<crate::settings::ops::system_logs::Sink>,
    pub(crate) openai_oauth_rate_limits: Arc<crate::accounts::openai_health::OAuthRateLimits>,
    pub(crate) credit_probes: Arc<crate::accounts::scheduling_threshold::CreditProbes>,
    pub(crate) codex_snapshots: Arc<crate::accounts::UsageProbeTimes>,
    pub(crate) profit_control: Arc<crate::accounts::profit_control::Registry>,
    pub(crate) ingress: Arc<crate::settings::ops::ingress::Runtime>,
    pub(crate) last_active: Arc<crate::auth::activity::Touches>,
    pub(crate) users: Loads,
    pub(crate) personal_keys: Loads,
    pub(crate) key_windows: Arc<Mutex<HashMap<String, std::collections::VecDeque<(Instant, u32)>>>>,
    pub(crate) ollama_activity: crate::accounts::ollama::Pending,
    pub(crate) grok_free_quota: Arc<crate::accounts::grok_quota::free::Cache>,
    pub(crate) accounts: Loads,
    pub(crate) admin_hash_slots: Arc<tokio::sync::Semaphore>,
}
impl Default for Activity {
    fn default() -> Self {
        Self {
            message_queues: Default::default(),
            system_logs: Default::default(),
            ingress: Default::default(),
            profit_control: Default::default(),
            credit_probes: Default::default(),
            codex_snapshots: Default::default(),
            openai_oauth_rate_limits: Default::default(),
            last_active: Default::default(),
            users: Loads::default(),
            personal_keys: Loads::default(),
            key_windows: Default::default(),
            ollama_activity: Default::default(),
            grok_free_quota: Default::default(),
            accounts: Loads::default(),
            admin_hash_slots: Arc::new(tokio::sync::Semaphore::new(4)),
        }
    }
}

impl Activity {
    pub(crate) async fn account_occupancy(
        &self,
        db: &mut sqlx::SqliteConnection,
    ) -> Result<HashMap<String, Occupancy>, sqlx::Error> {
        let mut loads = self.accounts.occupancy();
        for (id, occupied) in sqlx::query_as::<_, (String, u32)>(
            "SELECT account_id,occupied FROM live_bound_account_load",
        )
        .fetch_all(&mut *db)
        .await?
        {
            let active = &mut loads.entry(id).or_default().active;
            *active = active.saturating_add(occupied);
        }
        Ok(loads)
    }

    /// Snapshot used by user-facing counters. Live calls outlast their HTTP requests.
    pub(crate) async fn user_occupancy(
        &self,
        db: &mut sqlx::SqliteConnection,
        owner: Option<&str>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<HashMap<String, Occupancy>, sqlx::Error> {
        let mut query = sqlx::QueryBuilder::new(
            "SELECT user_id,count(DISTINCT slot) FROM live_concurrency_slots WHERE until_ms>",
        );
        query.push_bind(now.timestamp_millis());
        if let Some(id) = owner {
            query.push(" AND user_id=").push_bind(id);
        }
        query.push(" GROUP BY user_id");
        let sessions = query
            .build_query_as::<(String, u32)>()
            .fetch_all(db)
            .await?;
        let mut loads = match owner {
            Some(id) => HashMap::from([(id.to_owned(), self.users.occupancy_for(id))]),
            None => self.users.occupancy(),
        };
        for (id, count) in sessions {
            let active = &mut loads.entry(id).or_default().active;
            *active = active.saturating_add(count);
        }
        Ok(loads)
    }
}

/// Live requests in this process. Unsettled billing receipts have a separate lifetime.
#[derive(Clone, Default)]
pub(crate) struct Loads(Arc<Mutex<HashMap<String, Entry>>>);
#[derive(Default)]
struct Entry {
    usage: Occupancy,
    owners: HashMap<String, u32>,
    changed: Arc<tokio::sync::Notify>,
    next: u64,
    queue: std::collections::VecDeque<u64>,
}
impl Entry {
    fn key_activity(entry: Option<&Self>, key_id: &str) -> (Occupancy, usize, bool) {
        let Some(entry) = entry else {
            return Default::default();
        };
        let own = entry.owners.contains_key(key_id);
        (entry.usage, entry.owners.len() - usize::from(own), own)
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Occupancy {
    pub active: u32,
    pub waiting: u32,
}
pub(crate) struct Lease {
    loads: Loads,
    id: String,
    waiting: bool,
    ticket: u64,
    key_id: Option<String>,
}
pub(crate) enum WaitError {
    Full,
    Timeout,
    Storage(sqlx::Error),
}

impl Loads {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn lease(&self, id: &str, waiting: bool) -> Lease {
        Lease {
            loads: self.clone(),
            id: id.into(),
            waiting,
            ticket: 0,
            key_id: None,
        }
    }
    pub(crate) fn enter(&self, id: &str) -> Lease {
        self.lock().entry(id.into()).or_default().usage.active += 1;
        self.lease(id, false)
    }
    #[cfg(test)]
    pub(crate) fn try_enter(&self, id: &str, capacity: i64) -> Option<Lease> {
        self.try_enter_remaining(id, ceiling(capacity))
    }
    pub(crate) fn try_enter_remaining(&self, id: &str, remaining: i64) -> Option<Lease> {
        if remaining == 0 {
            return None;
        }
        let mut all = self.lock();
        let entry = all.entry(id.into()).or_default();
        if !entry.queue.is_empty() || i64::from(entry.usage.active) >= remaining {
            return None;
        }
        entry.usage.active += 1;
        Some(self.lease(id, false))
    }
    #[cfg(test)]
    pub(crate) async fn acquire(
        &self,
        id: &str,
        capacity: i64,
        max_waiting: u32,
        deadline: tokio::time::Instant,
    ) -> Result<Lease, WaitError> {
        self.acquire_with(id, capacity, max_waiting, deadline, None)
            .await
    }
    pub(crate) async fn acquire_user(
        &self,
        db: &sqlx::SqlitePool,
        id: &str,
        capacity: i64,
        max_waiting: u32,
        deadline: Instant,
    ) -> Result<Lease, WaitError> {
        self.acquire_with(
            id,
            capacity,
            max_waiting,
            deadline,
            Some((db, LiveOwner::User)),
        )
        .await
    }
    pub(crate) async fn acquire_account(
        &self,
        db: &sqlx::SqlitePool,
        id: &str,
        capacity: i64,
        max_waiting: u32,
        deadline: Instant,
    ) -> Result<Lease, WaitError> {
        self.acquire_with(
            id,
            capacity,
            max_waiting,
            deadline,
            Some((db, LiveOwner::Account)),
        )
        .await
    }
    async fn acquire_with(
        &self,
        id: &str,
        capacity: i64,
        max_waiting: u32,
        deadline: Instant,
        live: Option<(&sqlx::SqlitePool, LiveOwner)>,
    ) -> Result<Lease, WaitError> {
        let read_capacity = || async {
            let Some((pool, owner)) = live.filter(|_| capacity > 0) else {
                return Ok(ceiling(capacity));
            };
            tokio::time::timeout_at(deadline, async {
                let mut connection = pool.acquire().await?;
                match owner {
                    LiveOwner::User => {
                        remaining_user_slots(
                            &mut connection,
                            id,
                            capacity,
                            std::time::SystemTime::now().into(),
                        )
                        .await
                    }
                    LiveOwner::Account => {
                        let occupied: Option<i64> = sqlx::query_scalar(
                            "SELECT occupied FROM live_bound_account_load WHERE account_id=?",
                        )
                        .bind(id)
                        .fetch_optional(&mut *connection)
                        .await?;
                        Ok((capacity - occupied.unwrap_or(0)).max(0))
                    }
                }
            })
            .await
            .map_err(|_| WaitError::Timeout)?
            .map_err(WaitError::Storage)
        };
        let mut remaining = read_capacity().await?;
        let (notify, mut lease) = {
            let mut all = self.lock();
            let entry = all.entry(id.into()).or_default();
            if entry.queue.is_empty() && i64::from(entry.usage.active) < remaining {
                entry.usage.active += 1;
                return Ok(self.lease(id, false));
            }
            if entry.usage.waiting >= max_waiting.min(1024) {
                return Err(WaitError::Full);
            }
            entry.usage.waiting += 1;
            let mut lease = self.lease(id, true);
            lease.ticket = entry.next;
            entry.next = entry.next.wrapping_add(1);
            entry.queue.push_back(lease.ticket);
            (entry.changed.clone(), lease)
        };
        loop {
            if Instant::now() >= deadline {
                return Err(WaitError::Timeout);
            }
            let released = notify.notified();
            tokio::pin!(released);
            released.as_mut().enable();
            {
                let mut all = self.lock();
                let entry = all.get_mut(id).expect("waiter keeps its entry");
                if entry.queue.front() == Some(&lease.ticket)
                    && i64::from(entry.usage.active) < remaining
                {
                    entry.queue.pop_front();
                    entry.changed.notify_waiters();
                    entry.usage.waiting -= 1;
                    entry.usage.active += 1;
                    lease.waiting = false;
                    return Ok(lease);
                }
            }
            // A persistent call can close or miss its heartbeat without a local slot drop.
            let wake = if remaining < ceiling(capacity) {
                deadline.min(Instant::now() + Duration::from_millis(100))
            } else {
                deadline
            };
            if tokio::time::timeout_at(wake, released).await.is_err() && wake == deadline {
                return Err(WaitError::Timeout);
            }
            remaining = read_capacity().await?;
        }
    }
    pub(crate) fn occupancy_for(&self, id: &str) -> Occupancy {
        self.lock()
            .get(id)
            .map(|entry| entry.usage)
            .unwrap_or_default()
    }
    pub(crate) fn account_activity(&self, id: &str, key_id: &str) -> (Occupancy, usize, bool) {
        Entry::key_activity(self.lock().get(id), key_id)
    }

    pub(crate) fn account_activities<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
        key_id: &str,
    ) -> Vec<(Occupancy, usize, bool)> {
        let entries = self.lock();
        ids.map(|id| Entry::key_activity(entries.get(id), key_id))
            .collect()
    }
    pub(crate) fn get(&self, id: &str) -> u32 {
        self.lock().get(id).map_or(0, |entry| entry.usage.active)
    }
    pub(crate) fn active_counts<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
    ) -> HashMap<String, i64> {
        let entries = self.lock();
        ids.filter_map(|id| {
            let active = entries.get(id)?.usage.active;
            (active > 0).then(|| (id.to_owned(), i64::from(active)))
        })
        .collect()
    }
    pub(crate) fn occupancy(&self) -> HashMap<String, Occupancy> {
        self.lock()
            .iter()
            .map(|(id, e)| (id.clone(), e.usage))
            .collect()
    }
}
impl Lease {
    // A slot counts once per request. Multiple requests from one personal Key
    // share one owner until the last corresponding slot drops.
    pub(crate) async fn openai_owner(
        mut self,
        db: &mut sqlx::SqliteConnection,
        key_id: &str,
    ) -> Result<Self, sqlx::Error> {
        sqlx::query("INSERT INTO openai_account_last_scheduled(account_id,selected_at) VALUES(?,unixepoch())
            ON CONFLICT(account_id) DO UPDATE SET selected_at=excluded.selected_at WHERE selected_at<>excluded.selected_at")
            .bind(&self.id).execute(db).await?;
        self.attach_owner(key_id);
        Ok(self)
    }

    fn attach_owner(&mut self, key_id: &str) {
        debug_assert!(self.key_id.is_none() && !self.waiting);
        let mut entries = self.loads.lock();
        let entry = entries
            .get_mut(&self.id)
            .expect("live slot keeps its entry");
        *entry.owners.entry(key_id.to_owned()).or_default() += 1;
        self.key_id = Some(key_id.to_owned());
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut all = self.loads.lock();
        let entry = all.get_mut(&self.id).expect("live lease keeps its entry");
        if let Some(key_id) = &self.key_id {
            let count = entry
                .owners
                .get_mut(key_id)
                .expect("live slot keeps its owner");
            *count -= 1;
            if *count == 0 {
                entry.owners.remove(key_id);
            }
        }
        if self.waiting {
            entry.usage.waiting -= 1;
            entry.queue.retain(|&ticket| ticket != self.ticket);
            entry.changed.notify_waiters();
        } else {
            entry.usage.active -= 1;
            entry.changed.notify_waiters();
        }
        if entry.usage.waiting == 0 && entry.usage.active == 0 {
            all.remove(&self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use tokio::time::{Duration, Instant};

    #[tokio::test(start_paused = true)]
    async fn bounded_waiters_release_their_counts_on_drop_timeout_and_promotion() {
        let loads = Loads::default();
        let first = loads.try_enter("one", 1).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut queued = Box::pin(loads.acquire("one", 1, 1, deadline));
        assert!(queued.as_mut().now_or_never().is_none());
        assert!(matches!(
            loads.acquire("one", 1, 1, deadline).await,
            Err(WaitError::Full)
        ));
        assert_eq!(loads.occupancy()["one"].waiting, 1);
        drop(queued);
        assert_eq!(loads.occupancy()["one"].waiting, 0);
        assert!(matches!(
            loads.acquire("one", 1, 1, deadline).await,
            Err(WaitError::Timeout)
        ));
        assert_eq!(loads.get("one"), 1);
        let mut next =
            Box::pin(loads.acquire("one", 1, 1, Instant::now() + Duration::from_secs(1)));
        assert!(next.as_mut().now_or_never().is_none());
        drop(first);
        let active = next.await.ok().unwrap();
        let usage = loads.occupancy()["one"];
        assert_eq!((usage.active, usage.waiting), (1, 0));
        drop(active);
        assert!(loads.occupancy().is_empty());
    }
    #[test]
    fn per_request_leases_remove_an_owner_only_after_its_last_slot() {
        let loads = Loads::default();
        let mut first = loads.enter("account");
        let mut second = loads.enter("account");
        let mut third = loads.enter("account");
        first.attach_owner("a");
        second.attach_owner("a");
        third.attach_owner("b");
        let counts = |key| {
            let (load, others, own) = loads.account_activity("account", key);
            (load.active, others, own)
        };
        assert_eq!(counts("c"), (3, 2, false));
        drop(second);
        assert_eq!(counts("a"), (2, 1, true));
        drop(first);
        assert_eq!(counts("b"), (1, 0, true));
        drop(third);
        assert_eq!(counts("a"), (0, 0, false));
    }

    #[test]
    fn admin_password_work_is_bounded_per_store_and_shared_by_clones() {
        let first = Activity::default();
        let clone = first.clone();
        let held = clone.admin_hash_slots.try_acquire_many(4).unwrap();
        assert!(first.admin_hash_slots.try_acquire().is_err());
        assert!(Activity::default().admin_hash_slots.try_acquire().is_ok());
        drop(held);
        assert!(first.admin_hash_slots.try_acquire_many(4).is_ok());
    }
}
