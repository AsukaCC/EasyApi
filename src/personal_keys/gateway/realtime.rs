//! Process-local attempt counters. No request, user or credential identifiers.
use std::{collections::VecDeque, sync::Mutex, time::Instant};

#[derive(Default)]
struct State {
    active: u64,
    samples: VecDeque<Sample>,
}
struct Sample {
    at: Instant,
    count: u64,
    failed: u64,
    millis: u128,
}
#[derive(Default)]
pub(super) struct Metrics(Mutex<State>);
pub(super) struct Attempt<'a> {
    metrics: &'a Metrics,
    start: Instant,
    success: bool,
}
impl Metrics {
    pub(super) fn begin(&self) -> Attempt<'_> {
        self.0.lock().unwrap().active += 1;
        Attempt {
            metrics: self,
            start: Instant::now(),
            success: false,
        }
    }
    pub(super) fn snapshot(&self) -> (u64, u64, f64, f64) {
        let state = self.0.lock().unwrap();
        let now = Instant::now();
        let (count, errors, ms) = state
            .samples
            .iter()
            .filter(|s| now.duration_since(s.at).as_secs() < 60)
            .fold((0, 0, 0), |(n, e, t), s| {
                (n + s.count, e + s.failed, t + s.millis)
            });
        let denominator = count.max(1) as f64;
        (
            state.active,
            count,
            ms as f64 / denominator,
            100. * errors as f64 / denominator,
        )
    }
}
impl Attempt<'_> {
    pub(super) fn finish(mut self, success: bool) {
        self.success = success;
    }
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let mut state = self.metrics.0.lock().unwrap();
        state.active -= 1;
        let now = Instant::now();
        let samples = &mut state.samples;
        if samples
            .back()
            .is_none_or(|s| now.duration_since(s.at).as_secs() >= 1)
        {
            if samples.len() == 60 {
                samples.pop_front();
            }
            samples.push_back(Sample {
                at: now,
                count: 0,
                failed: 0,
                millis: 0,
            });
        }
        let sample = samples.back_mut().unwrap();
        sample.count += 1;
        sample.failed += u64::from(!self.success);
        sample.millis += now.duration_since(self.start).as_millis();
    }
}
