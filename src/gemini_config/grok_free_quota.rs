use super::parse_switch;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
#[serde(default)]
pub(super) struct Config {
    free_quota_soft_gate_enabled: bool,
    free_quota_token_limit: i64,
    free_quota_soft_gate_percent: i64,
    free_quota_window_hours: i64,
    free_quota_stats_cache_seconds: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            free_quota_soft_gate_enabled: true,
            free_quota_token_limit: 500_000,
            free_quota_soft_gate_percent: 95,
            free_quota_window_hours: 24,
            free_quota_stats_cache_seconds: 60,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FreeQuota {
    pub threshold: i64,
    pub window_us: i64,
    pub ttl: Duration,
}

impl Default for FreeQuota {
    fn default() -> Self {
        Config::default()
            .resolve(|_| None)
            .expect("valid Grok defaults")
    }
}

impl Config {
    pub(super) fn resolve(mut self, env: impl Fn(&str) -> Option<String>) -> Result<FreeQuota> {
        if let Some(value) = env("GATEWAY_GROK_FREE_QUOTA_SOFT_GATE_ENABLED") {
            self.free_quota_soft_gate_enabled =
                parse_switch(&value, "gateway.grok.free_quota_soft_gate_enabled")?;
        }
        for (key, field) in [
            (
                "GATEWAY_GROK_FREE_QUOTA_TOKEN_LIMIT",
                &mut self.free_quota_token_limit,
            ),
            (
                "GATEWAY_GROK_FREE_QUOTA_SOFT_GATE_PERCENT",
                &mut self.free_quota_soft_gate_percent,
            ),
            (
                "GATEWAY_GROK_FREE_QUOTA_WINDOW_HOURS",
                &mut self.free_quota_window_hours,
            ),
            (
                "GATEWAY_GROK_FREE_QUOTA_STATS_CACHE_SECONDS",
                &mut self.free_quota_stats_cache_seconds,
            ),
        ] {
            if let Some(value) = env(key) {
                *field = value
                    .trim()
                    .parse()
                    .with_context(|| format!("invalid {key}"))?;
            }
        }
        let ttl = Duration::from_secs(
            self.free_quota_stats_cache_seconds
                .try_into()
                .context("gateway.grok.free_quota_stats_cache_seconds must be nonnegative")?,
        );
        let limit = self.free_quota_token_limit;
        let percent = self.free_quota_soft_gate_percent;
        let threshold = if self.free_quota_soft_gate_enabled {
            ensure!(
                limit > 0 && (1..=100).contains(&percent) && self.free_quota_window_hours > 0,
                "invalid Grok free quota threshold or window"
            );
            (limit / 100) * percent + (limit % 100) * percent / 100
        } else {
            0
        };
        Ok(FreeQuota {
            threshold,
            ttl,
            window_us: self.free_quota_window_hours.saturating_mul(3_600_000_000),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides_preserve_rounding_and_zero_ttl() {
        let policy = FreeQuota::default();
        assert_eq!(policy.threshold, 475_000);
        assert_eq!(policy.window_us, 86_400_000_000);
        assert_eq!(policy.ttl.as_secs(), 60);
        let cfg: Config =
            serde_yaml_ng::from_str("free_quota_token_limit: 101\nfree_quota_window_hours: 1")
                .unwrap();
        let policy = cfg
            .resolve(|key| match key {
                "GATEWAY_GROK_FREE_QUOTA_STATS_CACHE_SECONDS" => Some("0".into()),
                "GATEWAY_GROK_FREE_QUOTA_SOFT_GATE_PERCENT" => Some("50".into()),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            (policy.threshold, policy.window_us, policy.ttl.as_secs()),
            (50, 3_600_000_000, 0)
        );
        for (key, value) in [
            ("GATEWAY_GROK_FREE_QUOTA_TOKEN_LIMIT", "0"),
            ("GATEWAY_GROK_FREE_QUOTA_SOFT_GATE_PERCENT", "101"),
            ("GATEWAY_GROK_FREE_QUOTA_WINDOW_HOURS", "0"),
            ("GATEWAY_GROK_FREE_QUOTA_STATS_CACHE_SECONDS", "-1"),
        ] {
            assert!(
                Config::default()
                    .resolve(|k| (k == key).then(|| value.into()))
                    .is_err()
            );
        }
    }
}
