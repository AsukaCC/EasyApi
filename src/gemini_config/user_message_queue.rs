use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Serialize,
    Throttle,
}

impl Mode {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "serialize" => Some(Self::Serialize),
            "throttle" => Some(Self::Throttle),
            _ => None,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Config {
    mode: String,
    enabled: bool,
    lock_ttl_ms: Option<i64>,
    wait_timeout_ms: Option<i64>,
    min_delay_ms: Option<i64>,
    max_delay_ms: Option<i64>,
    cleanup_interval_seconds: Option<i64>,
}

pub(crate) struct Policy {
    pub mode: Option<Mode>,
    pub ttl: Duration,
    pub wait: Duration,
    pub cleanup: Duration,
    min: Duration,
    max: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Config::default().policy()
    }
}

impl Config {
    pub(super) fn resolve(mut self) -> Result<Policy> {
        let env = |name| super::env_text(&format!("GATEWAY_USER_MESSAGE_QUEUE_{name}"));
        if let Some(value) = env("MODE") {
            self.mode = value;
        }
        if let Some(value) = env("ENABLED") {
            self.enabled = super::parse_switch(&value, "gateway.user_message_queue.enabled")?;
        }
        for (name, field) in [
            ("LOCK_TTL_MS", &mut self.lock_ttl_ms),
            ("WAIT_TIMEOUT_MS", &mut self.wait_timeout_ms),
            ("MIN_DELAY_MS", &mut self.min_delay_ms),
            ("MAX_DELAY_MS", &mut self.max_delay_ms),
            (
                "CLEANUP_INTERVAL_SECONDS",
                &mut self.cleanup_interval_seconds,
            ),
        ] {
            if let Some(value) = env(name) {
                *field = Some(
                    value
                        .parse()
                        .with_context(|| format!("invalid user_message_queue {name}"))?,
                );
            }
        }
        Ok(self.policy())
    }

    fn policy(&self) -> Policy {
        let ms = |raw: Option<i64>, default| {
            let value = raw.filter(|v| *v > 0).unwrap_or(default);
            Duration::from_nanos(value.saturating_mul(1_000_000) as u64)
        };
        let a = ms(self.min_delay_ms, 200);
        let b = ms(self.max_delay_ms, 2000);
        Policy {
            mode: Mode::parse(&self.mode).or(self.enabled.then_some(Mode::Serialize)),
            ttl: ms(self.lock_ttl_ms, 120000),
            wait: ms(self.wait_timeout_ms, 30000),
            min: a.min(b),
            max: a.max(b),
            cleanup: Duration::from_nanos(
                self.cleanup_interval_seconds
                    .unwrap_or(60)
                    .max(0)
                    .saturating_mul(1_000_000_000) as u64,
            ),
        }
    }
}

impl Policy {
    pub(crate) fn delay(&self, used: i64, base: i64) -> Duration {
        if base <= 0 {
            return self.min;
        }
        let base = i128::from(base);
        let weight = (10 * i128::from(used) - 5 * base).clamp(0, 3 * base);
        let span = (self.max - self.min).as_nanos();
        self.min + Duration::from_nanos((span * weight as u128 / (3 * base) as u128) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_mode_and_reversed_bounds_apply_to_the_load_curve() {
        let policy = Config {
            mode: "unknown".into(),
            enabled: true,
            min_delay_ms: Some(500),
            max_delay_ms: Some(200),
            ..Default::default()
        }
        .policy();
        assert_eq!(policy.mode, Some(Mode::Serialize));
        for (used, delay) in [(0, 200), (50, 200), (65, 350), (80, 500), (110, 500)] {
            assert_eq!(policy.delay(used, 100), Duration::from_millis(delay));
        }
        assert_eq!(Policy::default().mode, None);
    }
}
