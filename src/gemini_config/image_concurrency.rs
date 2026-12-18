use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(default)]
pub(crate) struct ImageConcurrency {
    pub enabled: bool,
    pub max_concurrent_requests: usize,
    pub overflow_mode: String,
    pub wait_timeout_seconds: u64,
    pub max_waiting_requests: usize,
}
impl Default for ImageConcurrency {
    fn default() -> Self {
        Self {
            enabled: false,
            max_concurrent_requests: 0,
            overflow_mode: "reject".into(),
            wait_timeout_seconds: 30,
            max_waiting_requests: 100,
        }
    }
}
impl ImageConcurrency {
    pub(super) fn configure(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        if let Some(raw) = get("GATEWAY_IMAGE_CONCURRENCY_ENABLED") {
            self.enabled = super::parse_switch(&raw, "gateway.image_concurrency.enabled")?;
        }
        for (name, field) in [
            (
                "GATEWAY_IMAGE_CONCURRENCY_MAX_CONCURRENT_REQUESTS",
                &mut self.max_concurrent_requests,
            ),
            (
                "GATEWAY_IMAGE_CONCURRENCY_MAX_WAITING_REQUESTS",
                &mut self.max_waiting_requests,
            ),
        ] {
            if let Some(raw) = get(name) {
                *field = raw.parse().with_context(|| format!("invalid {name}"))?;
            }
        }
        if let Some(raw) = get("GATEWAY_IMAGE_CONCURRENCY_WAIT_TIMEOUT_SECONDS") {
            self.wait_timeout_seconds = raw
                .parse()
                .context("invalid image concurrency wait timeout")?;
        }
        if let Some(raw) = get("GATEWAY_IMAGE_CONCURRENCY_OVERFLOW_MODE") {
            self.overflow_mode = raw;
        }
        self.overflow_mode = self.overflow_mode.trim().to_owned();
        anyhow::ensure!(
            matches!(self.overflow_mode.as_str(), "" | "reject" | "wait"),
            "unknown gateway.image_concurrency.overflow_mode"
        );
        Ok(())
    }
}
