use super::env_text;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct Aggregation {
    pub enabled: bool,
    pub interval_seconds: i64,
    pub lookback_seconds: i64,
    pub backfill_enabled: bool,
    pub backfill_max_days: i64,
    pub recompute_days: i64,
    pub retention: Retention,
}
impl Default for Aggregation {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_seconds: 60,
            lookback_seconds: 120,
            backfill_enabled: false,
            backfill_max_days: 31,
            recompute_days: 2,
            retention: Retention::default(),
        }
    }
}
#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct Retention {
    pub usage_logs_days: i64,
    pub usage_billing_dedup_days: i64,
    pub hourly_days: i64,
    pub daily_days: i64,
}
impl Default for Retention {
    fn default() -> Self {
        Self {
            usage_logs_days: 90,
            usage_billing_dedup_days: 365,
            hourly_days: 180,
            daily_days: 730,
        }
    }
}
impl Aggregation {
    pub(super) fn configure(&mut self) -> Result<()> {
        let value = |key: &str| env_text(&format!("DASHBOARD_AGGREGATION_{key}"));
        for (field, key) in [
            (&mut self.enabled, "ENABLED"),
            (&mut self.backfill_enabled, "BACKFILL_ENABLED"),
        ] {
            if let Some(raw) = value(key) {
                *field = super::parse_switch(&raw, &format!("dashboard_aggregation.{key}"))?;
            }
        }
        for (field, key) in [
            (&mut self.interval_seconds, "INTERVAL_SECONDS"),
            (&mut self.lookback_seconds, "LOOKBACK_SECONDS"),
            (&mut self.backfill_max_days, "BACKFILL_MAX_DAYS"),
            (&mut self.recompute_days, "RECOMPUTE_DAYS"),
            (
                &mut self.retention.usage_logs_days,
                "RETENTION_USAGE_LOGS_DAYS",
            ),
            (
                &mut self.retention.usage_billing_dedup_days,
                "RETENTION_USAGE_BILLING_DEDUP_DAYS",
            ),
            (&mut self.retention.hourly_days, "RETENTION_HOURLY_DAYS"),
            (&mut self.retention.daily_days, "RETENTION_DAILY_DAYS"),
        ] {
            if let Some(raw) = value(key) {
                *field = raw
                    .parse()
                    .context("invalid dashboard_aggregation integer")?;
            }
            ensure!(*field >= 0, "negative dashboard_aggregation setting");
        }
        ensure!(
            (!self.enabled && self.retention.usage_billing_dedup_days == 0)
                || self.retention.usage_billing_dedup_days >= self.retention.usage_logs_days,
            "dashboard_aggregation.retention.usage_billing_dedup_days must cover usage_logs_days"
        );
        if self.enabled {
            ensure!(
                self.interval_seconds > 0
                    && self.retention.usage_logs_days > 0
                    && self.retention.hourly_days > 0
                    && self.retention.daily_days > 0,
                "invalid dashboard_aggregation interval or retention"
            );
            ensure!(
                !self.backfill_enabled || self.backfill_max_days > 0,
                "invalid dashboard_aggregation backfill limit"
            );
        }
        Ok(())
    }
}
