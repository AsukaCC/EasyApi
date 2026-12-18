//! Process-local text model cooldowns shared by OAuth accounts on the same xAI team.
use crate::{
    Store,
    accounts::{crypto, dto::Object},
};
use std::{collections::HashMap, sync::Mutex};

#[derive(Default)]
pub(crate) struct Limits(Mutex<HashMap<Vec<u8>, i64>>);

fn key(store: &Store, credentials: &Object, model: &str) -> Option<Vec<u8>> {
    let team = credentials.get("team_id")?.as_str()?.trim();
    if team.is_empty() {
        return None;
    }
    let model = super::mapped_text_model(model).trim();
    if model.is_empty() {
        return None;
    }
    Some(crypto::tag(
        &store.1,
        b"grok-team-model",
        &serde_json::to_vec(&(team.to_lowercase(), model.to_lowercase())).ok()?,
    ))
}

pub(in crate::accounts) fn blocked(store: &Store, fields: &Object, model: &str, now: i64) -> bool {
    key(store, fields, model).is_some_and(|k| {
        store
            .16
            .0
            .lock()
            .unwrap()
            .get(&k)
            .is_some_and(|end| *end > now)
    })
}

fn deadline(now: i64, reset: Option<i64>, rejected: bool) -> Option<i64> {
    let until = reset.map(|end| {
        if end > now + 30 {
            end.min(now + 3600)
        } else {
            now + 600
        }
    });
    until.max(rejected.then_some(now + 600))
}

pub(super) fn observe(
    store: &Store,
    fields: &Object,
    model: &str,
    now: i64,
    reset: Option<i64>,
    rejected: bool,
) {
    let Some(until) = deadline(now, reset, rejected) else {
        return;
    };
    let Some(key) = key(store, fields, model) else {
        return;
    };
    let mut limits = store.16.0.lock().unwrap();
    limits.retain(|_, end| *end > now);
    let previous = limits.entry(key).or_insert(until);
    *previous = (*previous).max(until);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn team_model_window_uses_observed_deadline_and_provider_rejection_floor() {
        let now = 1000;
        assert_eq!(deadline(now, None, false), None);
        assert_eq!(deadline(now, None, true), Some(1600));
        assert_eq!(deadline(now, Some(1030), false), Some(1600));
        assert_eq!(deadline(now, Some(1031), false), Some(1031));
        assert_eq!(deadline(now, Some(1031), true), Some(1600));
        assert_eq!(deadline(now, Some(8600), true), Some(4600));
    }
}
