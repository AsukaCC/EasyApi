use crate::accounts::codex_catalog::{ManifestError, ManifestRequest};
use reqwest::header::HeaderValue;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub(super) struct Representation {
    pub body: Vec<u8>,
    pub etag: Option<HeaderValue>,
}

type Key = [u8; 32];
type Load = Result<Arc<Representation>, ManifestError>;

#[derive(Default)]
pub(super) struct Entries {
    saved: HashMap<Key, (Instant, Arc<Representation>)>,
    refreshing: HashMap<Key, watch::Receiver<Option<Load>>>,
}

impl Entries {
    pub(super) fn get(&mut self, key: &Key, now: Instant) -> Option<(Arc<Representation>, bool)> {
        let (time, value) = self.saved.get(key)?;
        let age = now.saturating_duration_since(*time);
        if age < Duration::from_secs(300) {
            return Some((value.clone(), age < Duration::from_secs(30)));
        }
        self.saved.remove(key);
        None
    }
    pub(super) fn put(&mut self, key: Key, doc: Arc<Representation>, now: Instant) {
        if doc.body.len() > 1 << 20 {
            self.saved.remove(&key);
            return;
        }
        if self.saved.len() >= 64 && !self.saved.contains_key(&key) {
            self.saved.retain(|_, (saved, _)| {
                now.saturating_duration_since(*saved) < Duration::from_secs(300)
            });
            if self.saved.len() >= 64
                && let Some(oldest) = self.saved.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| *k)
            {
                self.saved.remove(&oldest);
            }
        }
        self.saved.insert(key, (now, doc));
    }
}

#[derive(Default, Clone)]
pub(crate) struct ManifestCache(Arc<Mutex<Entries>>);

impl ManifestCache {
    pub(super) async fn load(
        &self,
        store: &crate::Store,
        id: &str,
        request: ManifestRequest,
    ) -> Load {
        let key = request.cache_key(id);
        let mut receiver = {
            let mut entries = self.0.lock().expect("manifest cache lock");
            let cached = entries.get(&key, Instant::now());
            if let Some((value, true)) = &cached {
                return Ok(value.clone());
            }
            let receiver = if let Some(rx) = entries.refreshing.get(&key) {
                rx.clone()
            } else {
                let (sender, rx) = watch::channel(None);
                entries.refreshing.insert(key, rx.clone());
                let cache = self.clone();
                let prior = cached.as_ref().map(|(v, _)| v.clone());
                let store = store.clone();
                tokio::spawn(async move {
                    let result = refresh(&store, request, prior).await;
                    let mut entries = cache.0.lock().expect("manifest cache lock");
                    if let Ok(doc) = &result {
                        entries.put(key, doc.clone(), Instant::now());
                    }
                    sender.send_replace(Some(result));
                    entries.refreshing.remove(&key);
                });
                rx
            };
            if let Some((stale, _)) = cached {
                return Ok(stale);
            }
            receiver
        };
        let result = receiver
            .wait_for(Option::is_some)
            .await
            .map_err(|_| ManifestError::Local("codex models manifest refresh interrupted"))?;
        result.as_ref().expect("completed manifest refresh").clone()
    }
}

async fn refresh(
    store: &crate::Store,
    request: ManifestRequest,
    prior: Option<Arc<Representation>>,
) -> Load {
    let tag = prior.as_ref().and_then(|doc| doc.etag.as_ref());
    let Some((body, etag)) = request.fetch(store, tag).await? else {
        return prior.ok_or(ManifestError::Local(
            "unexpected upstream 304 without cached manifest",
        ));
    };
    let invalid =
        || ManifestError::Retryable("codex models manifest upstream returned an invalid envelope");
    let raw = serde_json::from_slice::<Value>(&body).map_err(|_| invalid())?;
    if let Some(models) = raw.get("models") {
        if !models.is_array() {
            return Err(invalid());
        }
    } else {
        let entries = raw["data"].as_array().ok_or_else(invalid)?;
        if entries.iter().any(|r| !r.is_object() && !r.is_null())
            || !entries
                .iter()
                .any(|r| r["id"].as_str().is_some_and(|s| !s.trim().is_empty()))
        {
            return Err(invalid());
        }
    }
    Ok(Arc::new(Representation { body, etag }))
}
