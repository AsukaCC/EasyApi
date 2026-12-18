mod health;
use super::Error;
use crate::proxies::null_default;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const PLATFORMS: [&str; 1] = ["openai"];
const CATEGORIES: [&str; 17] = [
    "content_policy",
    "authentication",
    "context_limit",
    "invalid_request",
    "model_unsupported",
    "group_access",
    "quota_or_balance",
    "account_pool_unavailable",
    "rate_or_capacity",
    "timeout",
    "transport_or_stream",
    "upstream_forbidden",
    "not_found",
    "client_cancelled",
    "upstream_5xx",
    "internal",
    "other",
];

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Platform {
    #[serde(deserialize_with = "null_default")]
    pub(super) platform: String,
    #[serde(deserialize_with = "null_default")]
    pub(super) enabled: bool,
    pub(super) models: Option<Vec<String>>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Document {
    #[serde(skip_serializing, deserialize_with = "null_default")]
    pub version: i64,
    #[serde(skip_serializing, rename = "enabled")]
    _enabled: Option<bool>,
    #[serde(skip_serializing, rename = "updated_by")]
    _updated_by: Option<String>,
    #[serde(skip_serializing, rename = "updated_at")]
    _updated_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(deserialize_with = "null_default")]
    refresh_interval_seconds: i64,
    pub(super) platforms: Option<Vec<Platform>>,
    #[serde(deserialize_with = "null_default")]
    pub(super) group_ids: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub(super) health_thresholds: Thresholds,
    #[serde(deserialize_with = "null_default")]
    ignored_error_categories: Vec<String>,
}
impl Document {
    pub(super) fn normalize(&mut self) -> Result<(), Error> {
        match self.refresh_interval_seconds {
            0 => self.refresh_interval_seconds = 300,
            60 | 300 => (),
            _ => return Err(Error::invalid("refresh_interval_seconds must be 60 or 300")),
        }
        if self.group_ids.iter().any(String::is_empty) {
            return Err(Error::invalid("group_ids must be non-empty"));
        }
        self.group_ids.sort();
        self.group_ids.dedup();
        // The PG repository stores a uuid[] and returns the canonical spelling.
        for id in &mut self.group_ids {
            *id = uuid::Uuid::parse_str(id)
                .map_err(|_| Error::Storage)?
                .to_string();
        }
        for value in &mut self.ignored_error_categories {
            *value = value.trim().to_lowercase();
        }
        self.ignored_error_categories
            .retain(|v| CATEGORIES.contains(&v.as_str()));
        self.ignored_error_categories.sort();
        self.ignored_error_categories.dedup();
        self.health_thresholds.normalize();
        if let Some(platforms) = &mut self.platforms {
            let mut seen = BTreeSet::new();
            for p in platforms.iter_mut() {
                p.platform = p.platform.trim().to_lowercase();
                if p.platform.is_empty() {
                    return Err(Error::invalid("empty platform"));
                }
                if !PLATFORMS.contains(&p.platform.as_str()) {
                    return Err(Error::invalid(format!(
                        "unsupported platform {}",
                        p.platform
                    )));
                }
                if !seen.insert(p.platform.clone()) {
                    return Err(Error::invalid(format!("duplicate platform {}", p.platform)));
                }
                let models = p.models.get_or_insert_with(Vec::new);
                for m in models.iter_mut() {
                    *m = m.trim().to_owned();
                }
                models.retain(|m| !m.is_empty());
                models.sort();
                models.dedup();
            }
            platforms.sort_by(|a, b| a.platform.cmp(&b.platform));
        }
        Ok(())
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Thresholds {
    #[serde(deserialize_with = "null_default")]
    minimum_sample: i64,
    #[serde(deserialize_with = "null_default")]
    warning_error_rate: f64,
    #[serde(deserialize_with = "null_default")]
    critical_error_rate: f64,
    #[serde(deserialize_with = "null_default")]
    target_ttft_ms: i64,
    #[serde(deserialize_with = "null_default")]
    warning_ttft_ms: i64,
    #[serde(deserialize_with = "null_default")]
    critical_ttft_ms: i64,
    #[serde(deserialize_with = "null_default")]
    warning_cache_rate: f64,
    #[serde(deserialize_with = "null_default")]
    critical_cache_rate: f64,
    #[serde(deserialize_with = "null_default")]
    error_weight: f64,
    #[serde(deserialize_with = "null_default")]
    ttft_weight: f64,
    #[serde(deserialize_with = "null_default")]
    cache_weight: f64,
}
impl Thresholds {
    fn normalize(&mut self) {
        if self.minimum_sample <= 0 {
            self.minimum_sample = 50;
        }
        self.minimum_sample = self.minimum_sample.min(10000);
        if self.warning_error_rate <= 0.0 {
            self.warning_error_rate = 0.05;
        }
        if self.critical_error_rate <= 0.0 {
            self.critical_error_rate = 0.20;
        }
        self.critical_error_rate = self.critical_error_rate.max(self.warning_error_rate);
        if self.target_ttft_ms <= 0 {
            self.target_ttft_ms = 3000;
        }
        if self.warning_ttft_ms <= 0 {
            self.warning_ttft_ms = 3000;
        }
        if self.warning_ttft_ms < self.target_ttft_ms {
            self.warning_ttft_ms = self.target_ttft_ms.saturating_add(1);
        }
        if self.critical_ttft_ms <= 0 {
            self.critical_ttft_ms = 10000;
        }
        self.critical_ttft_ms = self.critical_ttft_ms.max(self.warning_ttft_ms);
        self.warning_cache_rate = self.warning_cache_rate.clamp(0.0, 1.0);
        self.critical_cache_rate = self.critical_cache_rate.clamp(0.0, self.warning_cache_rate);
        if self.error_weight <= 0.0 && self.ttft_weight <= 0.0 && self.cache_weight <= 0.0 {
            self.error_weight = 0.6;
            self.ttft_weight = 0.2;
            self.cache_weight = 0.2;
        }
    }
}

pub(super) fn stored(raw: &str) -> Result<Document, Error> {
    let mut value: Value = serde_json::from_str(raw).map_err(|_| Error::Storage)?;
    let mut defaults = Thresholds::default();
    defaults.normalize();
    let mut health = json!(defaults);
    if let Some(fields) = value["health_thresholds"].as_object() {
        for (key, v) in fields.iter().filter(|(_, v)| !v.is_null()) {
            health[key] = v.clone();
        }
    }
    let object = value.as_object_mut().ok_or(Error::Storage)?;
    object.insert("health_thresholds".into(), health);
    let mut doc: Document = serde_json::from_value(value).map_err(|_| Error::Storage)?;
    if let Some(platforms) = &mut doc.platforms {
        platforms.retain(|p| crate::accounts::managed_platform(&p.platform));
    }
    doc.health_thresholds.normalize();
    Ok(doc)
}

impl crate::Store {
    #[cfg(feature = "legacy-postgres")]
    pub fn can_read_monitor_document(raw: &str) -> bool {
        stored(raw).is_ok()
    }
}
