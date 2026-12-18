use super::{Error, Gateway, Result};
use crate::auth::scoped::ScopedPermission::OpsRead;
use axum::{extract::State, response::Response};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use tokio::sync::{Semaphore, SemaphorePermit};

pub(super) struct Lookups {
    slots: Semaphore,
    capacity: usize,
    total: AtomicU64,
    rejected: AtomicU64,
}
impl Lookups {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            slots: Semaphore::new(capacity),
            capacity,
            total: AtomicU64::new(0),
            rejected: AtomicU64::new(0),
        }
    }
    pub(super) fn acquire(&self) -> Result<SemaphorePermit<'_>> {
        self.total.fetch_add(1, Relaxed);
        self.slots.try_acquire().map_err(|_| {
            self.rejected.fetch_add(1, Relaxed);
            Error::new(
                503,
                "API_KEY_AUTH_OVERLOADED",
                "API key authentication is temporarily unavailable",
            )
        })
    }
    fn snapshot(&self) -> Value {
        json!({"in_flight":self.capacity-self.slots.available_permits(),"capacity":self.capacity,
            "total":self.total.load(Relaxed),"rejected":self.rejected.load(Relaxed)})
    }
}
pub(super) async fn read(
    State(g): State<Gateway>,
    credential: crate::auth::scoped::AdminCredential,
) -> std::result::Result<Response, crate::auth::Error> {
    let mut tx = g.store.0.begin().await?;
    if let Err(r) =
        crate::settings::ops::authorize(&g.store, &credential, &mut tx, OpsRead, false).await?
    {
        return Ok(r);
    }
    tx.commit().await?;
    // Authorization reads the current SQLite state on each lookup. The Redis
    // outbox and subscriber are absent in this deployment (upstream's nil-worker form).
    Ok(crate::proxies::success(json!({
        "outbox":{"running":false,"processed":0,"failures":0,"pending":0,"oldest_lag":0,
            "healthy_sla":0,"recovery_sla":0,"max_attempts":0},
        "subscriber":{"connected":false,"failures":0},
        "lookup":g.lookups.snapshot(),"invalid_abuse":g.failures.health()
    })))
}
