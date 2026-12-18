use anyhow::{Context, Result, ensure};
use bigdecimal::BigDecimal;
use num_traits::ToPrimitive;
use regex::Regex;
use std::{sync::LazyLock, time::Duration};

// Viper accepts Go durations with compound units and integer nanoseconds.
pub(crate) fn duration(raw: &str) -> Result<Duration> {
    let raw = raw.trim().strip_prefix('+').unwrap_or(raw.trim());
    if let Ok(nanos) = raw.parse::<i64>() {
        ensure!(nanos > 0, "duration must be positive");
        return Ok(Duration::from_nanos(nanos as u64));
    }
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]+(?:\.[0-9]*)?|\.[0-9]+)(ns|us|µs|μs|ms|s|m|h)").unwrap()
    });
    let mut rest = raw;
    let mut total = 0i64;
    while !rest.is_empty() {
        let part = PART.captures(rest).context("invalid duration")?;
        let scale: i64 = match &part[2] {
            "ns" => 1,
            "us" | "µs" | "μs" => 1000,
            "ms" => 1_000_000,
            "s" => 1_000_000_000,
            "m" => 60_000_000_000,
            "h" => 3_600_000_000_000,
            _ => unreachable!(),
        };
        let value: BigDecimal = part[1].parse().context("invalid duration")?;
        let nanos = (value * BigDecimal::from(scale))
            .to_i64()
            .context("duration out of range")?;
        total = total.checked_add(nanos).context("duration out of range")?;
        rest = &rest[part.get(0).unwrap().end()..];
    }
    ensure!(total > 0, "duration must be positive");
    Ok(Duration::from_nanos(total as u64))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Policy {
    pub timeout: Duration,
    pub max_waiting: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Policies {
    sticky: Policy,
    fallback: Policy,
}

impl Default for Policies {
    fn default() -> Self {
        Self {
            sticky: Policy {
                timeout: Duration::from_secs(120),
                max_waiting: 3,
            },
            fallback: Policy {
                timeout: Duration::from_secs(30),
                max_waiting: 100,
            },
        }
    }
}

impl Policies {
    pub(super) fn resolve(
        config: &super::Scheduling,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let mut policies = Self::default();
        for (policy, timeout, max_waiting, timeout_key, count_key) in [
            (
                &mut policies.sticky,
                &config.sticky_session_wait_timeout,
                config.sticky_session_max_waiting,
                "GATEWAY_SCHEDULING_STICKY_SESSION_WAIT_TIMEOUT",
                "GATEWAY_SCHEDULING_STICKY_SESSION_MAX_WAITING",
            ),
            (
                &mut policies.fallback,
                &config.fallback_wait_timeout,
                config.fallback_max_waiting,
                "GATEWAY_SCHEDULING_FALLBACK_WAIT_TIMEOUT",
                "GATEWAY_SCHEDULING_FALLBACK_MAX_WAITING",
            ),
        ] {
            if let Some(raw) = env(timeout_key).as_deref().or(timeout.as_deref()) {
                policy.timeout = duration(raw).with_context(|| format!("invalid {timeout_key}"))?;
            }
            if let Some(count) = env(count_key)
                .map(|s| s.parse::<u32>())
                .transpose()
                .with_context(|| format!("invalid {count_key}"))?
                .or(max_waiting)
            {
                ensure!(count > 0, "{count_key} must be positive");
                policy.max_waiting = count;
            }
        }
        Ok(policies)
    }

    pub(crate) fn for_account(self, bound_account_waiters: Option<u32>) -> Policy {
        if bound_account_waiters.is_some_and(|count| count < self.sticky.max_waiting) {
            self.sticky
        } else {
            self.fallback
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_account_switches_to_fallback_at_waiter_limit() {
        let defaults = Policies::default();
        assert_eq!(
            defaults.for_account(Some(2)),
            Policy {
                timeout: Duration::from_secs(120),
                max_waiting: 3
            }
        );
        assert_eq!(
            defaults.for_account(Some(3)),
            Policy {
                timeout: Duration::from_secs(30),
                max_waiting: 100
            }
        );
        assert_eq!(defaults.for_account(None), defaults.fallback);
        let file = serde_yaml_ng::from_str(
            "sticky_session_wait_timeout: 2m1s
sticky_session_max_waiting: 5
fallback_wait_timeout: 250ms
fallback_max_waiting: 8",
        )
        .unwrap();
        let custom = Policies::resolve(&file, |key| match key {
            "GATEWAY_SCHEDULING_STICKY_SESSION_MAX_WAITING" => Some("1".into()),
            "GATEWAY_SCHEDULING_FALLBACK_WAIT_TIMEOUT" => Some("75ms".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            custom.for_account(Some(0)),
            Policy {
                timeout: Duration::from_secs(121),
                max_waiting: 1
            }
        );
        assert_eq!(
            custom.for_account(Some(1)),
            Policy {
                timeout: Duration::from_millis(75),
                max_waiting: 8
            }
        );
        assert_eq!(custom.for_account(None), custom.fallback);
        for key in [
            "GATEWAY_SCHEDULING_STICKY_SESSION_MAX_WAITING",
            "GATEWAY_SCHEDULING_STICKY_SESSION_WAIT_TIMEOUT",
            "GATEWAY_SCHEDULING_FALLBACK_MAX_WAITING",
            "GATEWAY_SCHEDULING_FALLBACK_WAIT_TIMEOUT",
        ] {
            assert!(Policies::resolve(&file, |k| (k == key).then(|| "0".into())).is_err());
        }
    }
}
