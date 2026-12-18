use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub enabled: bool,
    pub max_range_days: i64,
    pub batch_size: i64,
    pub worker_interval_seconds: i64,
    pub task_timeout_seconds: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            max_range_days: 31,
            batch_size: 5000,
            worker_interval_seconds: 10,
            task_timeout_seconds: 1800,
        }
    }
}

impl Config {
    pub(super) fn configure(&mut self) -> Result<()> {
        if let Some(value) = super::env_text("USAGE_CLEANUP_ENABLED") {
            self.enabled = super::parse_switch(&value, "usage_cleanup.enabled")?;
        }
        for (name, field) in [
            ("MAX_RANGE_DAYS", &mut self.max_range_days),
            ("BATCH_SIZE", &mut self.batch_size),
            ("WORKER_INTERVAL_SECONDS", &mut self.worker_interval_seconds),
            ("TASK_TIMEOUT_SECONDS", &mut self.task_timeout_seconds),
        ] {
            if let Some(value) = super::env_text(&format!("USAGE_CLEANUP_{name}")) {
                *field = value.parse().context("invalid usage_cleanup integer")?;
            }
            ensure!(
                *field >= i64::from(self.enabled),
                "invalid usage_cleanup {name}"
            );
        }
        Ok(())
    }
}
