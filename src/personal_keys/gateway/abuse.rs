use super::{Error, Result};
use crate::gemini_config::InvalidAbuse;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

struct Bucket {
    start: Instant,
    failures: u64,
    block_until: Option<Instant>,
}
impl Bucket {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            failures: 0,
            block_until: None,
        }
    }
    fn remaining(&self, now: Instant) -> Option<Duration> {
        self.block_until
            .and_then(|end| end.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }
}
#[derive(Default)]
struct State {
    buckets: HashMap<Option<IpAddr>, Bucket>,
    overflow: Option<Bucket>,
    swept: Option<Instant>,
    recorded: u64,
    blocks: u64,
    rejected: u64,
    expired: u64,
    overflowed: u64,
    global_blocked: u64,
}
#[derive(Clone)]
pub(super) struct Failures {
    state: Arc<Mutex<State>>,
    config: InvalidAbuse,
}
impl Failures {
    pub fn new(config: InvalidAbuse) -> Self {
        Self {
            state: Default::default(),
            config,
        }
    }
    fn enabled(&self) -> bool {
        let c = self.config;
        c.enabled
            && c.threshold > 0
            && c.capacity > 0
            && c.window_seconds > 0
            && c.block_seconds > 0
    }
    fn sweep(&self, s: &mut State, now: Instant, ip: Option<IpAddr>) {
        let window = Duration::from_secs(self.config.window_seconds as u64);
        let valid = |b: &Bucket| now.saturating_duration_since(b.start) < window;
        let before = s.buckets.len();
        if s.buckets.get(&ip).is_some_and(|b| !valid(b)) {
            s.buckets.remove(&ip);
        }
        if s.buckets.len() >= self.config.capacity as usize
            && s.swept
                .is_none_or(|t| now - t >= Duration::from_millis(100))
        {
            s.buckets.retain(|_, b| valid(b));
            s.swept = Some(now);
        }
        s.expired += (before - s.buckets.len()) as u64;
    }
    pub(super) fn health(&self) -> serde_json::Value {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let enabled = self.enabled();
        serde_json::json!({"enabled":enabled,"tracked":s.buckets.len(),"capacity":if enabled{self.config.capacity}else{0},
          "recorded":s.recorded,"blocks":s.blocks,"rejected":s.rejected,"expired":s.expired,"overflowed":s.overflowed,"global_blocked":s.global_blocked})
    }
    pub fn check(&self, ip: Option<IpAddr>) -> Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        let mut state = self.state.lock().map_err(|_| Error::storage())?;
        let now = Instant::now();
        self.sweep(&mut state, now, ip);
        let overflow = state.buckets.len() >= self.config.capacity as usize
            && !state.buckets.contains_key(&ip);
        let entry = if overflow {
            state.overflow.as_ref()
        } else {
            state.buckets.get(&ip)
        };
        if let Some(remaining) = entry.and_then(|b| b.remaining(now)) {
            state.rejected += 1;
            state.global_blocked += u64::from(overflow);
            let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
            let mut error = Error::new(
                429,
                "INVALID_AUTH_RATE_LIMITED",
                "Too many invalid authentication attempts; retry later",
            );
            error.3 = Some(Box::new(seconds.into()));
            return Err(error);
        }
        Ok(())
    }
    pub fn record(&self, ip: Option<IpAddr>) -> Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        let mut state = self.state.lock().map_err(|_| Error::storage())?;
        let now = Instant::now();
        self.sweep(&mut state, now, ip);
        state.recorded += 1;
        let bucket = if state.buckets.len() >= self.config.capacity as usize
            && !state.buckets.contains_key(&ip)
        {
            state.overflowed += 1;
            state.overflow.get_or_insert_with(|| Bucket::new(now))
        } else {
            state.buckets.entry(ip).or_insert_with(|| Bucket::new(now))
        };
        if bucket.remaining(now).is_some() {
            return Ok(());
        }
        if now.saturating_duration_since(bucket.start)
            >= Duration::from_secs(self.config.window_seconds as u64)
        {
            *bucket = Bucket::new(now);
        }
        bucket.failures += 1;
        if bucket.failures >= self.config.threshold as u64 {
            let end = now
                .checked_add(Duration::from_secs(self.config.block_seconds as u64))
                .ok_or_else(Error::storage)?;
            bucket.start = end;
            bucket.failures = 0;
            bucket.block_until = Some(end);
            state.blocks += 1;
        }
        Ok(())
    }
}
