//! Validate the legacy monitor document before copying it unchanged into SQLite.
use crate::proxies::null_default;
use serde::Deserialize;
use serde_json::Value;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Platform {
    #[serde(deserialize_with = "null_default")]
    platform: String,
    #[serde(deserialize_with = "null_default")]
    enabled: bool,
    models: Option<Vec<String>>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Document {
    #[serde(deserialize_with = "null_default")]
    version: i64,
    #[serde(rename = "enabled")]
    _enabled: Option<bool>,
    #[serde(rename = "updated_by")]
    _updated_by: Option<String>,
    #[serde(rename = "updated_at")]
    _updated_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    #[serde(deserialize_with = "null_default")]
    refresh_interval_seconds: i64,
    platforms: Option<Vec<Platform>>,
    #[serde(deserialize_with = "null_default")]
    group_ids: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    health_thresholds: Thresholds,
    #[serde(deserialize_with = "null_default")]
    ignored_error_categories: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Thresholds {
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

impl crate::Store {
    pub fn can_read_monitor_document(raw: &str) -> bool {
        let Ok(Value::Object(mut fields)) = serde_json::from_str(raw) else {
            return false;
        };
        // The old decoder treats a missing or non-object set of thresholds as defaults.
        if !fields
            .get("health_thresholds")
            .is_some_and(Value::is_object)
        {
            fields.remove("health_thresholds");
        }
        serde_json::from_value::<Document>(Value::Object(fields)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;

    #[test]
    fn accepts_archived_monitor_settings_without_enabling_the_runtime() {
        for raw in [
            r#"{}"#,
            r#"{"health_thresholds":null,"platforms":[{"platform":"gemini"}]}"#,
            r#"{"health_thresholds":{"target_ttft_ms":null}}"#,
        ] {
            assert!(Store::can_read_monitor_document(raw));
        }
        for raw in [
            "[]",
            "null",
            r#"{"group_ids":true}"#,
            r#"{"health_thresholds":{"target_ttft_ms":"bad"}}"#,
        ] {
            assert!(!Store::can_read_monitor_document(raw));
        }
    }
}
