use super::decode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Runtime {
    evaluation_interval_seconds: i64,
    distributed_lock: Lock,
    silencing: Silencing,
    thresholds: Metrics,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Lock {
    enabled: bool,
    key: String,
    ttl_seconds: i64,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Silencing {
    enabled: bool,
    global_until_rfc3339: String,
    global_reason: String,
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "super::list"
    )]
    entries: Vec<Entry>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Entry {
    #[serde(skip_serializing_if = "Option::is_none")]
    rule_id: Option<String>,
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "super::list"
    )]
    severities: Vec<String>,
    until_rfc3339: String,
    reason: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Metrics {
    #[serde(skip_serializing_if = "Option::is_none")]
    sla_percent_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ttft_p99_ms_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_error_rate_percent_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    upstream_error_rate_percent_max: Option<f64>,
}
impl Metrics {
    pub(super) fn stored(raw: Option<Value>) -> Self {
        raw.and_then(|v| decode(v).ok()).unwrap_or(Self {
            sla_percent_min: Some(99.5),
            ttft_p99_ms_max: Some(500.),
            request_error_rate_percent_max: Some(5.),
            upstream_error_rate_percent_max: Some(5.),
        })
    }
    pub(super) fn update(input: Value) -> Result<Value, &'static str> {
        let m: Self = decode(input)?;
        if m.sla_percent_min
            .is_some_and(|n| !(0.0..=100.).contains(&n))
        {
            return Err("sla_percent_min must be between 0 and 100");
        }
        if m.ttft_p99_ms_max.is_some_and(|n| n < 0.) {
            return Err("ttft_p99_ms_max must be >= 0");
        }
        if m.request_error_rate_percent_max
            .is_some_and(|n| !(0.0..=100.).contains(&n))
        {
            return Err("request_error_rate_percent_max must be between 0 and 100");
        }
        if m.upstream_error_rate_percent_max
            .is_some_and(|n| !(0.0..=100.).contains(&n))
        {
            return Err("upstream_error_rate_percent_max must be between 0 and 100");
        }
        Ok(json!(m))
    }
}
impl Runtime {
    fn normalize(&mut self) {
        let lock = &mut self.distributed_lock;
        lock.key = lock.key.trim().to_owned();
        if lock.key.is_empty() {
            lock.key = "ops:alert:evaluator:leader".into();
        }
        if lock.ttl_seconds <= 0 {
            lock.ttl_seconds = 30;
        }
        let s = &mut self.silencing;
        s.global_until_rfc3339 = s.global_until_rfc3339.trim().to_owned();
        s.global_reason = s.global_reason.trim().to_owned();
        for entry in &mut s.entries {
            entry.until_rfc3339 = entry.until_rfc3339.trim().to_owned();
            entry.reason = entry.reason.trim().to_owned();
        }
    }
    pub(super) fn stored(raw: Option<Value>) -> Self {
        let mut r = raw.and_then(|v| decode(v).ok()).unwrap_or_else(|| Self {
            distributed_lock: Lock {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        });
        if r.evaluation_interval_seconds <= 0 {
            r.evaluation_interval_seconds = 60;
        }
        r.normalize();
        r
    }
    pub(super) fn update(input: Value) -> Result<Value, &'static str> {
        let mut r: Self = decode(input)?;
        if !(1..=86400).contains(&r.evaluation_interval_seconds) {
            return Err("evaluation_interval_seconds must be between 1 and 86400");
        }
        let lock = &r.distributed_lock;
        if lock.enabled {
            if lock.key.trim().is_empty() {
                return Err("distributed_lock.key is required");
            }
            if !(1..=86400).contains(&lock.ttl_seconds) {
                return Err("distributed_lock.ttl_seconds must be between 1 and 86400");
            }
        }
        let s = &r.silencing;
        if s.enabled {
            if !s.global_until_rfc3339.trim().is_empty()
                && chrono::DateTime::parse_from_rfc3339(&s.global_until_rfc3339).is_err()
            {
                return Err("silencing time must be RFC3339");
            }
            for e in &s.entries {
                if e.until_rfc3339.trim().is_empty() {
                    return Err("silencing.entries.until_rfc3339 is required");
                }
                if chrono::DateTime::parse_from_rfc3339(&e.until_rfc3339).is_err() {
                    return Err("silencing.entries.until_rfc3339 must be RFC3339");
                }
            }
        }
        r.normalize();
        Ok(json!(r))
    }
}

impl Runtime {
    pub(super) fn interval(&self) -> i64 {
        if (1..=86400).contains(&self.evaluation_interval_seconds) {
            self.evaluation_interval_seconds
        } else {
            60
        }
    }
    pub(super) fn leader(&self) -> Option<(&str, i64)> {
        self.distributed_lock.enabled.then_some((
            &self.distributed_lock.key,
            self.distributed_lock.ttl_seconds,
        ))
    }
    pub(super) fn muted(&self, id: &str, severity: &str, now: i64) -> bool {
        let settings = &self.silencing;
        let until = |s: &str| {
            chrono::DateTime::parse_from_rfc3339(s.trim())
                .ok()
                .map(|t| t.timestamp_micros())
        };
        settings.enabled
            && (until(&settings.global_until_rfc3339).is_some_and(|t| t > now)
                || settings.entries.iter().any(|e| {
                    until(&e.until_rfc3339).is_some_and(|t| t >= now)
                        && e.rule_id.as_deref().is_none_or(|r| r == id)
                        && (e.severities.is_empty()
                            || e.severities
                                .iter()
                                .any(|s| s.trim().eq_ignore_ascii_case(severity.trim())))
                }))
    }
}
