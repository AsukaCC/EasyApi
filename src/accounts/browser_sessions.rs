//! Short-lived authorization code exchanges are private to one service instance.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

struct Entry<T> {
    expires: Instant,
    data: Arc<AsyncMutex<T>>,
}

pub(crate) struct BrowserSessions<T> {
    entries: Mutex<HashMap<String, Entry<T>>>,
    cleanup: OnceLock<()>,
}

impl<T> Default for BrowserSessions<T> {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            cleanup: OnceLock::new(),
        }
    }
}

pub(super) enum ClaimError {
    Missing,
    Busy,
}

impl<T: Send + 'static> BrowserSessions<T> {
    pub(super) fn insert(self: &Arc<Self>, id: String, session: T) {
        self.entries.lock().expect("OAuth sessions lock").insert(
            id,
            Entry {
                expires: Instant::now() + Duration::from_secs(30 * 60),
                data: Arc::new(AsyncMutex::new(session)),
            },
        );
        self.cleanup.get_or_init(|| {
            let weak = Arc::downgrade(self);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(300)).await;
                    let Some(sessions) = weak.upgrade() else {
                        break;
                    };
                    let now = Instant::now();
                    sessions
                        .entries
                        .lock()
                        .expect("OAuth sessions lock")
                        .retain(|_, entry| entry.expires > now);
                }
            });
        });
    }

    pub(super) fn acquire(&self, id: &str) -> Result<OwnedMutexGuard<T>, ClaimError> {
        let entries = self.entries.lock().expect("OAuth sessions lock");
        let entry = entries
            .get(id)
            .filter(|e| e.expires > Instant::now())
            .ok_or(ClaimError::Missing)?;
        entry
            .data
            .clone()
            .try_lock_owned()
            .map_err(|_| ClaimError::Busy)
    }

    pub(super) fn consume(&self, id: &str) {
        self.entries.lock().expect("OAuth sessions lock").remove(id);
    }

    #[cfg(test)]
    pub(super) fn expire(&self, id: &str) {
        self.entries.lock().unwrap().get_mut(id).unwrap().expires = Instant::now();
    }
}
