use super::parse_switch;
use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Log {
    pub level: String,
    pub caller: bool,
    pub stacktrace_level: String,
    pub sampling: Sampling,
}
impl Default for Log {
    fn default() -> Self {
        Self {
            level: "info".into(),
            caller: true,
            stacktrace_level: "error".into(),
            sampling: Sampling::default(),
        }
    }
}
#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Sampling {
    pub enabled: bool,
    pub initial: i64,
    pub thereafter: i64,
}
impl Default for Sampling {
    fn default() -> Self {
        Self {
            enabled: false,
            initial: 100,
            thereafter: 100,
        }
    }
}
impl Log {
    pub(super) fn configure(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        if let Some(raw) = get("LOG_LEVEL") {
            self.level = raw;
        }
        if let Some(raw) = get("LOG_STACKTRACE_LEVEL") {
            self.stacktrace_level = raw;
        }
        if let Some(raw) = get("LOG_CALLER") {
            self.caller = parse_switch(&raw, "log.caller")?;
        }
        if let Some(raw) = get("LOG_SAMPLING_ENABLED") {
            self.sampling.enabled = parse_switch(&raw, "log.sampling.enabled")?;
        }
        for (key, n) in [
            ("LOG_SAMPLING_INITIAL", &mut self.sampling.initial),
            ("LOG_SAMPLING_THEREAFTER", &mut self.sampling.thereafter),
        ] {
            if let Some(raw) = get(key) {
                *n = raw.parse().context("invalid log sampling count")?;
            }
            anyhow::ensure!(
                *n >= i64::from(self.sampling.enabled),
                "invalid log sampling count"
            );
        }
        self.level = self.level.trim().to_ascii_lowercase();
        self.stacktrace_level = self.stacktrace_level.trim().to_ascii_lowercase();
        anyhow::ensure!(
            matches!(self.level.as_str(), "debug" | "info" | "warn" | "error"),
            "invalid log.level"
        );
        anyhow::ensure!(
            matches!(self.stacktrace_level.as_str(), "none" | "error" | "fatal"),
            "invalid log.stacktrace_level"
        );
        Ok(())
    }
}
