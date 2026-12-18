use super::{Error, Result, crypto, dto::Object, probe_account::Account};
use crate::Store;
use axum::http::StatusCode;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Binding {
    credentials: Vec<u8>,
    proxy_id: Option<String>,
    proxy_tag: Option<Vec<u8>>,
    proxy_status: Option<String>,
}
impl Binding {
    pub(super) fn new(store: &Store, account: &Account, credentials: &Object) -> Result<Self> {
        Ok(Self {
            credentials: crypto::credential_tag(
                &store.1,
                &account.platform,
                &account.kind,
                credentials,
            )?,
            proxy_id: account.proxy_id.clone(),
            proxy_tag: account.proxy.as_ref().map(|p| p.tag.clone()),
            proxy_status: account.proxy.as_ref().map(|p| p.status.clone()),
        })
    }
}

type Slot<T> = AsyncMutex<Option<Entry<T>>>;
struct Entry<T> {
    finished: Instant,
    binding: Binding,
    expires: Instant,
    result: T,
}
pub(super) struct Cache<T, const CAP: usize>(Mutex<HashMap<String, Arc<Slot<T>>>>);
impl<T, const CAP: usize> Default for Cache<T, CAP> {
    fn default() -> Self {
        Self(Default::default())
    }
}
impl<T: Clone, const CAP: usize> Cache<T, CAP> {
    fn slot(&self, id: &str) -> Result<Arc<Slot<T>>> {
        let mut slots = self.0.lock().expect("account quota cache");
        if let Some(slot) = slots.get(id) {
            return Ok(slot.clone());
        }
        if slots.len() >= CAP {
            let idle = slots
                .iter()
                .filter(|(_, s)| Arc::strong_count(s) == 1)
                .min_by_key(|(_, s)| {
                    s.try_lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|e| e.expires))
                })
                .map(|(id, _)| id.clone())
                .ok_or(Error::ProxyFailure(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "",
                    "Account usage refresh busy",
                ))?;
            slots.remove(&idle);
        }
        Ok(slots.entry(id.to_owned()).or_default().clone())
    }
    pub(super) async fn read(
        &self,
        id: &str,
        binding: &Binding,
        force: bool,
        fetch: impl Future<Output = T>,
        ttl: impl FnOnce(&T) -> Duration,
    ) -> Result<T> {
        let requested = Instant::now();
        let slot = self.slot(id)?;
        let mut entry = slot.lock().await;
        if let Some(hit) = entry.as_ref()
            && &hit.binding == binding
            && hit.expires > Instant::now()
            && (!force || hit.finished >= requested)
        {
            return Ok(hit.result.clone());
        }
        let result = fetch.await;
        let finished = Instant::now();
        *entry = Some(Entry {
            binding: binding.clone(),
            expires: finished + ttl(&result),
            finished,
            result: result.clone(),
        });
        Ok(result)
    }
}
