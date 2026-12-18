use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub observe_only: bool,
    pub system_operation_ttl_seconds: i64,
    pub processing_timeout_seconds: i64,
    pub default_ttl_seconds: i64,
    pub failed_retry_backoff_seconds: i64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            observe_only: true,
            default_ttl_seconds: 86400,
            processing_timeout_seconds: 30,
            system_operation_ttl_seconds: 3600,
            failed_retry_backoff_seconds: 5,
        }
    }
}
impl Config {
    pub(super) fn configure(&mut self) -> Result<()> {
        if let Some(raw) = super::env_text("IDEMPOTENCY_OBSERVE_ONLY") {
            self.observe_only = super::parse_switch(&raw, "idempotency.observe_only")?;
        }
        for (name, field) in [
            (
                "SYSTEM_OPERATION_TTL_SECONDS",
                &mut self.system_operation_ttl_seconds,
            ),
            (
                "PROCESSING_TIMEOUT_SECONDS",
                &mut self.processing_timeout_seconds,
            ),
            ("DEFAULT_TTL_SECONDS", &mut self.default_ttl_seconds),
            (
                "FAILED_RETRY_BACKOFF_SECONDS",
                &mut self.failed_retry_backoff_seconds,
            ),
        ] {
            if let Some(raw) = super::env_text(&format!("IDEMPOTENCY_{name}")) {
                *field = raw.parse().context("invalid idempotency interval")?;
            }
            ensure!(*field > 0, "idempotency {name} must be positive");
        }
        Ok(())
    }
}
