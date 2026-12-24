//! Per-process slot admission. Billing and credential checks still run in SQLite after a wait.
pub(super) mod stream;
use super::{Error, Gateway, Result};
use crate::load::{Lease, WaitError};
use sqlx::SqliteConnection;
use std::time::Duration;
use tokio::time::Instant;

fn error(e: WaitError, kind: &str) -> Error {
    match e {
        WaitError::Storage(err) => err.into(),
        WaitError::Full => Error::new(
            429,
            "gateway_queue_full",
            "Too many pending requests, please retry later",
        ),
        WaitError::Timeout => Error::new(
            429,
            "gateway_concurrency_limit",
            &format!("Concurrency limit exceeded for {kind}, please retry later"),
        ),
    }
}
pub(super) struct UserSlot {
    user: Lease,
    _key: Lease,
}
impl UserSlot {
    pub(super) fn id(&self) -> &str {
        self.user.id()
    }
}

pub(super) fn key(g: &Gateway, id: &str) -> Result<Lease> {
    let policy = &g.store.gateway_policy();
    let cap = policy.key_concurrency;
    let slot = g
        .store
        .2
        .personal_keys
        .try_enter_remaining(id, if cap == 0 { i64::MAX } else { i64::from(cap) })
        .ok_or_else(|| {
            Error::new(
                429,
                "key_concurrency_limit",
                "Too many concurrent requests for this key",
            )
        })?;
    if policy.key_rpm > 0 {
        let now = Instant::now();
        let mut windows = g.store.2.key_windows.lock().unwrap();
        if windows.len() >= 4096 && !windows.contains_key(id) {
            windows.retain(|_, q| {
                q.back().is_some_and(|(t, _)| {
                    now.saturating_duration_since(*t) < Duration::from_secs(60)
                })
            });
        }
        let q = windows.entry(id.into()).or_default();
        while q
            .front()
            .is_some_and(|(t, _)| now.saturating_duration_since(*t) >= Duration::from_secs(60))
        {
            q.pop_front();
        }
        if q.iter().map(|(_, n)| u64::from(*n)).sum::<u64>() >= u64::from(policy.key_rpm) {
            let mut err = Error::new(429, "key_rpm_limit", "Request rate limit exceeded");
            err.3 = Some(Box::new(axum::http::HeaderValue::from(
                60 - now.saturating_duration_since(q[0].0).as_secs(),
            )));
            return Err(err);
        }
        if let Some((t, count)) = q.back_mut()
            && now.saturating_duration_since(*t) < Duration::from_secs(1)
        {
            *count += 1
        } else {
            q.push_back((now, 1))
        }
    }
    Ok(slot)
}

pub(super) async fn user(g: &Gateway, id: &str, key_id: &str, cap: i64) -> Result<UserSlot> {
    let user = stream::ping_while(g.store.2.users.acquire_user(
        &g.store.0,
        id,
        cap,
        20,
        Instant::now() + Duration::from_secs(30),
    ))
    .await
    .map_err(|e| error(e, "user"))?;
    Ok(UserSlot {
        user,
        _key: key(g, key_id)?,
    })
}

pub(super) struct AccountWait {
    held: Option<Lease>,
    pub(super) deadline: Option<Instant>,
}
impl AccountWait {
    pub(super) fn new() -> Self {
        Self {
            held: None,
            deadline: None,
        }
    }
    pub(super) fn held_id(&self) -> Option<&str> {
        self.held.as_ref().map(Lease::id)
    }
    pub(super) async fn release_overpriced(
        &mut self,
        db: &mut SqliteConnection,
        gate: &crate::accounts::profit_control::Gate,
    ) -> Result<Option<String>> {
        let Some(held) = self.held.as_ref() else {
            return Ok(None);
        };
        if super::profit::account_eligible(db, held.id(), gate).await? {
            return Ok(None);
        }
        let account = held.id().to_owned();
        self.held.take();
        Ok(Some(account))
    }

    pub(super) async fn select_routed(
        &mut self,
        g: &Gateway,
        db: &mut SqliteConnection,
        account: &mut crate::accounts::openai_ws::Account,
    ) -> Result<std::result::Result<Lease, i64>> {
        if let Some(slot) = account.scheduled_slot.take() {
            return Ok(Ok(slot));
        }
        self.select(g, db, &account.id).await
    }

    // If no slot is immediately available, the caller rolls back before sleeping
    // and repeats account selection and authorization under a fresh snapshot.
    pub(super) async fn select(
        &mut self,
        g: &Gateway,
        db: &mut SqliteConnection,
        id: &str,
    ) -> Result<std::result::Result<Lease, i64>> {
        let (limit, live): (i64, i64) =
            sqlx::query_as("SELECT d.concurrency,coalesce(l.occupied,0) FROM upstream_account_data d LEFT JOIN live_bound_account_load l ON l.account_id=d.account_id WHERE d.account_id=?")
                .bind(id)
                .fetch_one(db)
                .await?;
        let remaining = if limit > 0 {
            (limit - live).max(0)
        } else {
            i64::MAX
        };
        if let Some(held) = self.held.take()
            && held.id() == id
            && i64::from(g.store.2.accounts.get(id)) <= remaining
        {
            return Ok(Ok(held));
        }
        Ok(g.store
            .2
            .accounts
            .try_enter_remaining(id, remaining)
            .ok_or(limit))
    }
    pub(super) async fn wait(
        &mut self,
        g: &Gateway,
        id: &str,
        limit: i64,
        session_bound: bool,
    ) -> Result<()> {
        let waiting = session_bound.then(|| g.store.2.accounts.occupancy_for(id).waiting);
        let policy = g.store.8.account_wait.for_account(waiting);
        let limit_at = Instant::now() + policy.timeout;
        let deadline = self.deadline.unwrap_or(limit_at).min(limit_at);
        self.deadline = Some(deadline);
        self.held = Some(
            stream::ping_while(g.store.2.accounts.acquire_account(
                &g.store.0,
                id,
                limit,
                policy.max_waiting,
                deadline,
            ))
            .await
            .map_err(|e| error(e, "account"))?,
        );
        Ok(())
    }
}
