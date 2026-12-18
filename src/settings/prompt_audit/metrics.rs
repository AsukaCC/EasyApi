use super::scanner::{Failure, Verdict};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Default)]
struct Counts {
    allowed: u64,
    flagged: u64,
    blocked: u64,
    unavailable: u64,
    invalid: u64,
    timeouts: u64,
    sum_ms: u64,
    max_ms: u64,
    latencies: VecDeque<u64>,
}
#[derive(Default)]
pub(super) struct Metrics {
    counts: Mutex<Counts>,
    pub failovers: AtomicU64,
    pub bulkhead_full: AtomicU64,
    pub record_failed: AtomicU64,
}
impl Metrics {
    pub fn observe(&self, outcome: Result<Verdict, Failure>, ms: u64) {
        let mut c = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        match outcome {
            Ok(Verdict::Pass) => c.allowed += 1,
            Ok(Verdict::Flag) => c.flagged += 1,
            Ok(Verdict::Block) => c.blocked += 1,
            Err(e) if e.code == "prompt_guard_invalid_response" => c.invalid += 1,
            Err(e) => {
                c.unavailable += 1;
                c.timeouts += u64::from(e.timeout);
            }
        }
        c.sum_ms = c.sum_ms.saturating_add(ms);
        c.max_ms = c.max_ms.max(ms);
        if c.latencies.len() == 2048 {
            c.latencies.pop_front();
        }
        c.latencies.push_back(ms);
    }
    pub fn snapshot(&self) -> Value {
        let c = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let total = c.allowed + c.flagged + c.blocked + c.unavailable + c.invalid;
        let mut samples: Vec<_> = c.latencies.iter().copied().collect();
        let mut data = json!({"total":total,"allowed":c.allowed,"flagged":c.flagged,"blocked":c.blocked,
            "unavailable":c.unavailable,"invalid":c.invalid,"timeouts":c.timeouts,"failovers":self.failovers.load(Ordering::Relaxed),
            "bulkhead_full":self.bulkhead_full.load(Ordering::Relaxed),"record_failed":self.record_failed.load(Ordering::Relaxed),
            "latency_count":total,"latency_max_ms":c.max_ms,"latency_avg_ms":c.sum_ms.checked_div(total).unwrap_or(0)});
        drop(c);
        samples.sort_unstable();
        for (key, percent) in [
            ("latency_p50_ms", 50),
            ("latency_p95_ms", 95),
            ("latency_p99_ms", 99),
        ] {
            data[key] = json!(
                samples
                    .get(samples.len().saturating_sub(1) * percent / 100)
                    .copied()
                    .unwrap_or(0)
            );
        }
        data
    }
}
