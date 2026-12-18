//! Process-local OpenAI scheduler observations and per-credential transient cooldowns.
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Eq, Hash, PartialEq)]
pub(crate) struct Key {
    account: String,
    model: String,
    credential_tag: [u8; 32],
    parent_tag: Option<[u8; 32]>,
}

impl Key {
    pub(crate) fn new(
        account: &str,
        model: &str,
        tag: &[u8],
        parent_tag: Option<&[u8]>,
    ) -> Option<Self> {
        let model = model.trim();
        if account.is_empty() || model.is_empty() || model.len() > 512 {
            return None;
        }
        Some(Self {
            account: account.into(),
            model: model.to_lowercase(),
            credential_tag: tag.try_into().ok()?,
            parent_tag: parent_tag.map(TryInto::try_into).transpose().ok()?,
        })
    }
}

struct Entry {
    hits: u8,
    last_failure: Instant,
    last_used: Instant,
}

const TTL: Duration = Duration::from_secs(1800);
const CAPACITY: usize = 4096;

#[derive(Default)]
pub(crate) struct Transient {
    cooldowns: Mutex<HashMap<Key, Entry>>,
    samples: Mutex<HashMap<String, (ScheduleSample, Instant)>>,
    requests: Mutex<HashMap<Key, std::collections::VecDeque<(Instant, u32)>>>,
    rotations: Mutex<HashMap<String, u64>>,
    model_until: Mutex<HashMap<Key, Instant>>,
}

#[derive(Default, Copy, Clone)]
pub(crate) struct ScheduleSample {
    pub error_rate: f64,
    pub ttft_ms: Option<f64>,
}

impl Transient {
    pub(crate) async fn report(
        &self,
        store: &crate::Store,
        account: &str,
        success: bool,
        first_token_ms: Option<i64>,
    ) {
        let _ = store;
        self.record(account, success, first_token_ms)
    }

    fn decay(sample: &mut (ScheduleSample, Instant), now: Instant) {
        sample.0.error_rate *=
            0.5_f64.powf(now.saturating_duration_since(sample.1).as_secs() as f64 / 120.);
        sample.1 = now;
    }
    fn record(&self, account: &str, success: bool, first_token_ms: Option<i64>) {
        self.feedback(account, success, first_token_ms, 0.2)
    }
    pub(crate) fn capacity_failure(&self, account: &str) {
        self.feedback(account, false, None, 0.4)
    }
    fn feedback(&self, account: &str, success: bool, first_token_ms: Option<i64>, alpha: f64) {
        let mut samples = self.samples.lock().unwrap();
        let now = Instant::now();
        let entry = samples
            .entry(account.into())
            .or_insert((ScheduleSample::default(), now));
        Self::decay(entry, now);
        let sample = &mut entry.0;
        sample.error_rate = alpha * f64::from(!success) + (1. - alpha) * sample.error_rate;
        if let Some(ms) = first_token_ms.filter(|v| *v > 0).map(|v| v as f64) {
            sample.ttft_ms = Some(sample.ttft_ms.map_or(ms, |old| 0.2 * ms + 0.8 * old));
        }
    }
    pub(crate) fn sample(&self, account: &str) -> ScheduleSample {
        self.samples
            .lock()
            .unwrap()
            .get(account)
            .copied()
            .map(|mut s| {
                Self::decay(&mut s, Instant::now());
                s.0
            })
            .unwrap_or_default()
    }
    // Allocate the index only when a policy actually needs rotation. Concurrent
    // selectors cannot observe the same index while waiting on upstream headers.
    pub(crate) fn next_cursor(&self, key: &str) -> u64 {
        let mut map = self.rotations.lock().unwrap();
        if map.len() >= CAPACITY
            && !map.contains_key(key)
            && let Some(old) = map.keys().next().cloned()
        {
            map.remove(&old);
        }
        let cursor = map.entry(key.to_owned()).or_default();
        let previous = *cursor;
        *cursor = previous.wrapping_add(1);
        previous
    }
    pub(crate) fn sent(&self, key: &Key) {
        let now = Instant::now();
        let mut all = self.requests.lock().unwrap();
        if all.len() >= CAPACITY && !all.contains_key(key) {
            all.retain(|_, q| {
                q.back()
                    .is_some_and(|(t, _)| now.duration_since(*t) < Duration::from_secs(60))
            });
            if all.len() >= CAPACITY
                && let Some(old) = all.keys().next().cloned()
            {
                all.remove(&old);
            }
        }
        let q = all.entry(key.clone()).or_default();
        if let Some((t, count)) = q.back_mut()
            && now.duration_since(*t) < Duration::from_secs(1)
        {
            *count = count.saturating_add(1);
        } else {
            if q.len() >= 60 {
                q.pop_front();
            }
            q.push_back((now, 1));
        }
    }
    pub(crate) fn recent(&self, key: &Key) -> u64 {
        let now = Instant::now();
        self.requests.lock().unwrap().get(key).map_or(0, |q| {
            q.iter()
                .filter(|(t, _)| now.saturating_duration_since(*t) < Duration::from_secs(60))
                .map(|(_, n)| u64::from(*n))
                .sum()
        })
    }
    pub(crate) fn cool_model(&self, key: &Key, secs: u64) {
        let now = Instant::now();
        let mut map = self.model_until.lock().unwrap();
        if map.len() >= CAPACITY {
            map.retain(|_, end| *end > now);
        }
        if map.len() < CAPACITY || map.contains_key(key) {
            let until = now + Duration::from_secs(secs.clamp(1, 86400));
            map.entry(key.clone())
                .and_modify(|old| *old = (*old).max(until))
                .or_insert(until);
        }
    }

    pub(crate) fn fail(&self, key: &Key, now: Instant) {
        let mut entries = self.cooldowns.lock().unwrap();
        if entries.len() >= CAPACITY
            && !entries.contains_key(key)
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| k.clone())
        {
            entries.remove(&oldest);
        }
        let entry = entries.entry(key.clone()).or_insert(Entry {
            hits: 0,
            last_failure: now,
            last_used: now,
        });
        if now < entry.last_failure || now - entry.last_failure > TTL {
            entry.hits = 0;
        }
        entry.hits = entry.hits.saturating_add(1);
        entry.last_failure = now;
        entry.last_used = now;
    }

    pub(crate) fn blocked(&self, key: &Key, now: Instant) -> bool {
        if self
            .model_until
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|t| *t > now)
        {
            return true;
        }
        let mut entries = self.cooldowns.lock().unwrap();
        let Some(entry) = entries.get_mut(key) else {
            return false;
        };
        let age = now.saturating_duration_since(entry.last_failure);
        if age > TTL {
            entries.remove(key);
            return false;
        }
        entry.last_used = now;
        let seconds = match entry.hits {
            0 | 1 => 0,
            2 => 10,
            _ => 45,
        };
        age < Duration::from_secs(seconds)
    }

    pub(crate) fn success(&self, key: &Key) {
        self.cooldowns.lock().unwrap().remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_feedback_is_per_account_and_only_positive_ttft_updates_the_average() {
        let state = Transient::default();
        state.record("a", false, None);
        assert_eq!(state.sample("a").error_rate, 0.2);
        state.record("a", true, Some(200));
        state.record("a", true, Some(100));
        state.record("a", true, Some(0));
        let sample = state.sample("a");
        assert_eq!(sample.ttft_ms, Some(180.0));
        assert!((sample.error_rate - 0.1024).abs() < 1e-12);
        assert_eq!(state.sample("b").ttft_ms, None);
    }

    #[test]
    fn transient_streak_is_scoped_and_expires_independently_of_cooldown() {
        let state = Transient::default();
        let key = Key::new("a", " Model ", &[0; 32], None).unwrap();
        let other = Key::new("a", "other", &[0; 32], None).unwrap();
        let rotated = Key::new("a", "MODEL", &[1; 32], None).unwrap();
        let now = Instant::now();
        let later = |seconds| now + Duration::from_secs(seconds);
        state.fail(&key, now);
        assert!(!state.blocked(&key, now));
        state.fail(&key, later(900));
        assert!(state.blocked(&key, later(909)));
        assert!(!state.blocked(&key, later(910)));
        assert!(!state.blocked(&other, later(903)));
        assert!(!state.blocked(&rotated, later(903)));
        state.fail(&key, later(911));
        assert!(state.blocked(&key, later(955)));
        assert!(!state.blocked(&key, later(956)));
        state.success(&key);
        state.fail(&key, later(960));
        assert!(!state.blocked(&key, later(960)));
        state.fail(&key, later(3000));
        assert!(!state.blocked(&key, later(3000)));
        assert!(Key::new("", "model", &[0; 32], None).is_none());
        assert!(Key::new("a", &"x".repeat(513), &[0; 32], None).is_none());
    }
}
