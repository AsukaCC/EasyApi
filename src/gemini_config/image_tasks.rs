use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ImageTaskQueue {
    worker_count: i32,
    max_attempts: i32,
    claim_idle_seconds: i32,
}

impl ImageTaskQueue {
    pub(crate) fn workers(self) -> i32 {
        positive(self.worker_count, 2)
    }
    pub(crate) fn attempts(self) -> i32 {
        positive(self.max_attempts, 3)
    }
    pub(crate) fn idle(self) -> i32 {
        positive(self.claim_idle_seconds, 300)
    }
    pub(super) fn configure(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        for (name, field) in [
            (
                "GATEWAY_IMAGE_TASK_QUEUE_WORKER_COUNT",
                &mut self.worker_count,
            ),
            (
                "GATEWAY_IMAGE_TASK_QUEUE_MAX_ATTEMPTS",
                &mut self.max_attempts,
            ),
            (
                "GATEWAY_IMAGE_TASK_QUEUE_CLAIM_IDLE_SECONDS",
                &mut self.claim_idle_seconds,
            ),
        ] {
            if let Some(raw) = get(name) {
                *field = raw.parse().with_context(|| format!("invalid {name}"))?;
            }
        }
        Ok(())
    }
}
fn positive(value: i32, default: i32) -> i32 {
    if value > 0 { value } else { default }
}
