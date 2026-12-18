//! Response affinity ends on individual expiry, capacity eviction or socket retirement.
use super::Continuation;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};
use tokio::time::Instant;

const MAX_BINDINGS: usize = 65536;

#[derive(Default)]
pub(super) struct ResponseHistory {
    responses: HashMap<String, HashMap<u64, Arc<Continuation>>>,
    slots: HashMap<u64, HashSet<String>>,
    expiration: BTreeSet<(Instant, u64, String)>,
}

impl ResponseHistory {
    pub(super) fn lookup(
        &self,
        id: &str,
        key: &str,
        group: Option<&str>,
        now: Instant,
    ) -> Option<&Arc<Continuation>> {
        let mut matches = self.responses.get(id)?.values().filter(|entry| {
            entry.expires > now
                && entry.binding.key_id == key
                && entry.binding.group.as_deref() == group
        });
        let entry = matches.next()?;
        matches.next().is_none().then_some(entry)
    }

    pub(super) fn current(&self, entry: &Arc<Continuation>) -> bool {
        self.lookup(
            &entry.anchor.id,
            &entry.binding.key_id,
            entry.binding.group.as_deref(),
            Instant::now(),
        )
        .is_some_and(|current| Arc::ptr_eq(current, entry))
    }

    pub(super) fn insert(&mut self, entry: Arc<Continuation>) {
        let slot = entry.slot_id;
        let id = &entry.anchor.id;
        if let Some(old) = self
            .responses
            .entry(id.clone())
            .or_default()
            .insert(slot, entry.clone())
        {
            self.expiration.remove(&(old.expires, slot, id.clone()));
        }
        self.slots.entry(slot).or_default().insert(id.clone());
        self.expiration.insert((entry.expires, slot, id.clone()));
        let now = Instant::now();
        // Bound work under the pool mutex when a large batch expires together.
        // Each insertion adds at most one entry above the capacity limit.
        for _ in 0..512 {
            let Some((deadline, _, _)) = self.expiration.first() else {
                break;
            };
            if *deadline > now && self.expiration.len() <= MAX_BINDINGS {
                break;
            }
            let (_, slot, id) = self
                .expiration
                .pop_first()
                .expect("nonempty expiration index");
            self.remove_response(slot, &id);
            if let Some(ids) = self.slots.get_mut(&slot) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.slots.remove(&slot);
                }
            }
        }
    }

    fn remove_response(&mut self, slot: u64, id: &str) -> Option<Arc<Continuation>> {
        let entries = self.responses.get_mut(id)?;
        let entry = entries.remove(&slot);
        if entries.is_empty() {
            self.responses.remove(id);
        }
        entry
    }

    pub(super) fn remove_slot(&mut self, slot: u64) {
        if let Some(ids) = self.slots.remove(&slot) {
            for id in ids {
                if let Some(entry) = self.remove_response(slot, &id) {
                    self.expiration.remove(&(entry.expires, slot, id));
                }
            }
        }
    }
}
