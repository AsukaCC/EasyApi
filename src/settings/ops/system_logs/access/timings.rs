use super::DIMENSIONS;
use serde_json::{Value, json};
use std::time::Instant;

#[derive(Clone)]
pub(super) struct Timings {
    routing_start: Instant,
    auth_ms: u64,
    routing_ms: Option<u64>,
    upstream_ms: Option<u64>,
    response_ms: Option<u64>,
    first_token_ms: Option<u64>,
    forward_start: Option<Instant>,
}

fn elapsed(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(crate) fn begin_routing(handler_start: Instant) {
    let _ = DIMENSIONS.try_with(|ctx| {
        ctx.lock().unwrap_or_else(|e| e.into_inner()).timings = Some(Timings {
            routing_start: Instant::now(),
            auth_ms: elapsed(handler_start),
            routing_ms: None,
            upstream_ms: None,
            response_ms: None,
            first_token_ms: None,
            forward_start: None,
        });
    });
}

fn update(f: impl FnOnce(&mut Timings)) {
    let _ = DIMENSIONS.try_with(|ctx| {
        if let Some(t) = &mut ctx.lock().unwrap_or_else(|e| e.into_inner()).timings {
            f(t);
        }
    });
}

pub(crate) fn begin_forward() {
    update(|t| {
        t.routing_ms = Some(elapsed(t.routing_start));
        t.forward_start = Some(Instant::now());
        t.response_ms = None;
        t.upstream_ms = None;
        t.first_token_ms = None;
    });
}

pub(crate) fn upstream_finished(start: Instant) {
    update(|t| t.upstream_ms = Some(elapsed(start)));
}

pub(crate) fn first_token() {
    update(|t| t.first_token_ms = t.forward_start.map(elapsed));
}

pub(crate) fn forward_finished(returned_result: bool) {
    update(|t| {
        let Some(start) = t.forward_start.take() else {
            return;
        };
        let total = elapsed(start);
        // Fixed handler keeps the full duration when both rounded values are equal.
        t.response_ms = Some(match t.upstream_ms {
            Some(ms) if ms > 0 && total > ms => total - ms,
            _ => total,
        });
        if !returned_result {
            t.first_token_ms = None;
        }
    });
}

impl Timings {
    pub(super) fn add_fields(&self, value: &mut Value) {
        for (key, measurement) in [
            ("auth_latency_ms", Some(self.auth_ms)),
            ("routing_latency_ms", self.routing_ms),
            ("upstream_latency_ms", self.upstream_ms),
            ("response_latency_ms", self.response_ms),
            ("time_to_first_token_ms", self.first_token_ms),
        ] {
            if let Some(ms) = measurement {
                value[key] = json!(ms);
            }
        }
    }
}
