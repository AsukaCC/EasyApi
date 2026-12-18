use super::decode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Email {
    pub(super) alert: Alert,
    report: Report,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Alert {
    pub(super) enabled: bool,
    #[serde(deserialize_with = "super::list")]
    pub(super) recipients: Vec<String>,
    pub(super) min_severity: String,
    pub(super) rate_limit_per_hour: i64,
    batching_window_seconds: i64,
    include_resolved_alerts: bool,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Report {
    enabled: bool,
    #[serde(deserialize_with = "super::list")]
    recipients: Vec<String>,
    daily_summary_enabled: bool,
    daily_summary_schedule: String,
    weekly_summary_enabled: bool,
    weekly_summary_schedule: String,
    error_digest_enabled: bool,
    error_digest_schedule: String,
    error_digest_min_count: i64,
    account_health_enabled: bool,
    account_health_schedule: String,
    account_health_error_rate_threshold: f64,
}
#[derive(Default, Deserialize)]
struct Changes {
    alert: Option<Alert>,
    report: Option<Report>,
}

impl Email {
    pub(super) fn stored(raw: Option<Value>) -> Self {
        let mut cfg = raw.and_then(|v| decode(v).ok()).unwrap_or_else(|| Self {
            alert: Alert {
                enabled: true,
                ..Default::default()
            },
            report: Report {
                error_digest_min_count: 10,
                account_health_error_rate_threshold: 10.,
                ..Default::default()
            },
        });
        cfg.normalize();
        cfg
    }
    fn normalize(&mut self) {
        self.alert.min_severity = self.alert.min_severity.trim().into();
        let r = &mut self.report;
        for (value, default) in [
            (&mut r.daily_summary_schedule, "0 9 * * *"),
            (&mut r.weekly_summary_schedule, "0 9 * * 1"),
            (&mut r.error_digest_schedule, "0 9 * * *"),
            (&mut r.account_health_schedule, "0 9 * * *"),
        ] {
            *value = match value.trim() {
                "" => default,
                s => s,
            }
            .to_owned();
        }
    }
    pub(super) fn update(mut self, input: Value) -> Result<Value, &'static str> {
        let keep_alert_recipients = input["alert"]["recipients"].is_null();
        let keep_report_recipients = input["report"]["recipients"].is_null();
        let changes: Changes = decode(input)?;
        if let Some(mut a) = changes.alert {
            if keep_alert_recipients {
                a.recipients = self.alert.recipients;
            }
            self.alert = a;
        }
        if let Some(mut r) = changes.report {
            if keep_report_recipients {
                r.recipients = self.report.recipients;
            }
            self.report = r;
        }
        if self.alert.rate_limit_per_hour < 0 {
            return Err("alert.rate_limit_per_hour must be >= 0");
        }
        if self.alert.batching_window_seconds < 0 {
            return Err("alert.batching_window_seconds must be >= 0");
        }
        if !matches!(
            self.alert.min_severity.trim(),
            "" | "critical" | "warning" | "info"
        ) {
            return Err("alert.min_severity must be one of: critical, warning, info, or empty");
        }
        if self.report.error_digest_min_count < 0 {
            return Err("report.error_digest_min_count must be >= 0");
        }
        if !(0.0..=100.).contains(&self.report.account_health_error_rate_threshold) {
            return Err("report.account_health_error_rate_threshold must be between 0 and 100");
        }
        self.normalize();
        Ok(json!(self))
    }
}
