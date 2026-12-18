use super::{env_text, parse_switch};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::time::Duration;
use tokio::{
    sync::{Mutex, Semaphore, SemaphorePermit},
    time::Instant,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct TokenRefresh {
    enabled: Option<bool>,
    check_interval_minutes: Option<i64>,
    refresh_before_expiry_hours: Option<f64>,
    candidate_page_size: Option<i64>,
    cycle_timeout_seconds: Option<i64>,
    provider_concurrency: Option<i64>,
    provider_qps: Option<i64>,
    provider_failure_threshold: Option<i64>,
    attempt_timeout_seconds: Option<i64>,
    max_retries: Option<i64>,
    retry_backoff_seconds: Option<i64>,
}

pub(crate) struct RefreshGate {
    pub enabled: bool,
    pub check_interval: Duration,
    pub window_seconds: i64,
    pub page_size: u32,
    pub cycle_timeout: Duration,
    pub concurrency: usize,
    slots: Semaphore,
    next: Mutex<Instant>,
    interval: Duration,
    pub threshold: u32,
    pub timeout: Duration,
    pub attempts: u32,
    pub backoff: Duration,
}

impl TokenRefresh {
    pub(super) fn apply_env(&mut self) -> Result<()> {
        if let Some(raw) = env_text("TOKEN_REFRESH_ENABLED") {
            self.enabled = Some(parse_switch(&raw, "token_refresh.enabled")?);
        }
        if let Some(raw) = env_text("TOKEN_REFRESH_REFRESH_BEFORE_EXPIRY_HOURS") {
            self.refresh_before_expiry_hours = Some(
                raw.parse()
                    .context("invalid TOKEN_REFRESH_REFRESH_BEFORE_EXPIRY_HOURS")?,
            );
        }
        for (key, field) in [
            (
                "TOKEN_REFRESH_CHECK_INTERVAL_MINUTES",
                &mut self.check_interval_minutes,
            ),
            (
                "TOKEN_REFRESH_CANDIDATE_PAGE_SIZE",
                &mut self.candidate_page_size,
            ),
            (
                "TOKEN_REFRESH_CYCLE_TIMEOUT_SECONDS",
                &mut self.cycle_timeout_seconds,
            ),
            (
                "TOKEN_REFRESH_PROVIDER_CONCURRENCY",
                &mut self.provider_concurrency,
            ),
            ("TOKEN_REFRESH_PROVIDER_QPS", &mut self.provider_qps),
            (
                "TOKEN_REFRESH_PROVIDER_FAILURE_THRESHOLD",
                &mut self.provider_failure_threshold,
            ),
            (
                "TOKEN_REFRESH_ATTEMPT_TIMEOUT_SECONDS",
                &mut self.attempt_timeout_seconds,
            ),
            ("TOKEN_REFRESH_MAX_RETRIES", &mut self.max_retries),
            (
                "TOKEN_REFRESH_RETRY_BACKOFF_SECONDS",
                &mut self.retry_backoff_seconds,
            ),
        ] {
            if let Some(value) = env_text(key) {
                *field = Some(value.parse().with_context(|| format!("invalid {key}"))?);
            }
        }
        Ok(())
    }
    pub(super) fn gate(&self) -> RefreshGate {
        let bounded = |value: Option<i64>, default: i64, max: i64| {
            value.filter(|v| *v > 0).unwrap_or(default).min(max) as u32
        };
        let concurrency = bounded(self.provider_concurrency, 4, 32) as usize;
        let minutes = bounded(
            self.check_interval_minutes,
            5,
            (i64::MAX / 1_000_000_000) / 60,
        );
        let window_seconds = (self.refresh_before_expiry_hours.unwrap_or(0.5) * 3600.) as i64;
        RefreshGate {
            enabled: self.enabled.unwrap_or(true),
            check_interval: Duration::from_secs(u64::from(minutes) * 60),
            window_seconds: window_seconds.clamp(3600, i64::MAX / 1_000_000_000),
            page_size: bounded(self.candidate_page_size, 200, 1000),
            cycle_timeout: Duration::from_secs(
                bounded(self.cycle_timeout_seconds, 240, 3600).into(),
            ),
            concurrency,
            slots: Semaphore::new(concurrency),
            next: Mutex::new(Instant::now()),
            interval: Duration::from_secs(1) / bounded(self.provider_qps, 2, 100),
            threshold: bounded(self.provider_failure_threshold, 3, 100),
            timeout: Duration::from_secs(bounded(self.attempt_timeout_seconds, 15, 300).into()),
            attempts: bounded(Some(self.max_retries.unwrap_or(3)), 1, 10),
            backoff: Duration::from_secs(
                self.retry_backoff_seconds.unwrap_or(2).clamp(0, 30) as u64
            ),
        }
    }
}
impl Default for RefreshGate {
    fn default() -> Self {
        TokenRefresh::default().gate()
    }
}
impl RefreshGate {
    pub(crate) async fn acquire(&self) -> SemaphorePermit<'_> {
        let slot = self.slots.acquire().await.expect("refresh gate stays open");
        let mut next = self.next.lock().await;
        tokio::time::sleep_until(*next).await;
        *next = Instant::now() + self.interval;
        slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periodic_refresh_uses_the_deployment_window_and_scan_limits() {
        let defaults = TokenRefresh::default().gate();
        assert!(defaults.enabled);
        assert_eq!(defaults.check_interval, Duration::from_secs(300));
        assert_eq!(defaults.window_seconds, 3600);
        assert_eq!(defaults.page_size, 200);
        assert_eq!(defaults.cycle_timeout, Duration::from_secs(240));
        let custom:TokenRefresh=serde_yaml_ng::from_str("enabled: false\ncheck_interval_minutes: 2\nrefresh_before_expiry_hours: 1.25\ncandidate_page_size: 4000\ncycle_timeout_seconds: 7200").unwrap();
        let settings = custom.gate();
        assert!(!settings.enabled);
        assert_eq!(settings.check_interval, Duration::from_secs(120));
        assert_eq!(settings.window_seconds, 4500);
        assert_eq!(settings.page_size, 1000);
        assert_eq!(settings.cycle_timeout, Duration::from_secs(3600));
    }
}
