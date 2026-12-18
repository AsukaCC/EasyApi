use super::decode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Advanced {
    pub(super) data_retention: Retention,
    aggregation: Aggregation,
    openai_account_quota_auto_pause: QuotaDefaults,
    ignore_count_tokens_errors: bool,
    ignore_context_canceled: bool,
    ignore_no_available_accounts: bool,
    ignore_invalid_api_key_errors: bool,
    ignore_insufficient_balance_errors: bool,
    display_openai_token_stats: bool,
    display_alert_events: bool,
    auto_refresh_enabled: bool,
    auto_refresh_interval_seconds: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Retention {
    pub(super) cleanup_enabled: bool,
    pub(super) cleanup_schedule: String,
    pub(super) error_log_retention_days: i64,
    pub(super) minute_metrics_retention_days: i64,
    pub(super) hourly_metrics_retention_days: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Aggregation {
    aggregation_enabled: bool,
}

#[derive(Default, Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct QuotaDefaults {
    #[serde(deserialize_with = "null_ratio")]
    pub default_threshold_5h: f64,
    #[serde(deserialize_with = "null_ratio")]
    pub default_threshold_7d: f64,
}

fn null_ratio<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or_default())
}

impl Advanced {
    fn defaults(cleanup_enabled: bool) -> Self {
        Self {
            data_retention: Retention {
                cleanup_enabled,
                cleanup_schedule: "0 2 * * *".into(),
                error_log_retention_days: 30,
                minute_metrics_retention_days: 30,
                hourly_metrics_retention_days: 30,
            },
            ignore_count_tokens_errors: true,
            ignore_context_canceled: true,
            ignore_invalid_api_key_errors: true,
            display_alert_events: true,
            auto_refresh_interval_seconds: 30,
            ..Default::default()
        }
    }

    fn ignore_error(&self, count_tokens: bool, client_body: &[u8]) -> bool {
        if count_tokens && self.ignore_count_tokens_errors {
            return true;
        }
        let captured = &client_body[..client_body.len().min(8192)];
        let body = String::from_utf8_lossy(captured).to_ascii_lowercase();
        let parsed = serde_json::from_slice::<Value>(captured).ok();
        let message = parsed
            .as_ref()
            .and_then(|value| {
                if value["error"].is_object() {
                    value["error"]["message"].as_str()
                } else {
                    value["message"].as_str()
                }
            })
            .unwrap_or("")
            .to_ascii_lowercase();
        let contains = |s: &str| body.contains(s) || message.contains(s);
        (self.ignore_context_canceled && contains("context canceled"))
            || (self.ignore_no_available_accounts && contains("no available accounts"))
            || (self.ignore_invalid_api_key_errors
                && (body.contains("invalid_api_key") || body.contains("api_key_required")))
            || (self.ignore_insufficient_balance_errors
                && (contains("insufficient balance")
                    || contains("insufficient account balance")
                    || body.contains("insufficient_quota")))
    }

    fn normalize(&mut self) {
        self.ignore_invalid_api_key_errors = true;
        let q = &mut self.openai_account_quota_auto_pause;
        q.default_threshold_5h = q.default_threshold_5h.clamp(0., 1.);
        q.default_threshold_7d = q.default_threshold_7d.clamp(0., 1.);
        let r = &mut self.data_retention;
        for n in [
            &mut r.error_log_retention_days,
            &mut r.minute_metrics_retention_days,
            &mut r.hourly_metrics_retention_days,
        ] {
            if *n < 0 {
                *n = 30;
            }
        }
        if self.auto_refresh_interval_seconds <= 0 {
            self.auto_refresh_interval_seconds = 30;
        }
    }

    // Cleanup overlays the decoded defaults directly. Unlike the GET serializer,
    // negative stored days and an empty stored schedule inherit deployment values.
    pub(super) fn cleanup_overlay(raw: &str, enabled: bool) -> Option<Retention> {
        let mut v = json!(Self::defaults(enabled));
        super::overlay(&mut v, serde_json::from_str(raw).ok()?);
        serde_json::from_value::<Self>(v)
            .ok()
            .map(|cfg| cfg.data_retention)
    }

    pub(super) fn stored(raw: Option<Value>, cleanup: bool) -> Self {
        let defaults = Self::defaults(cleanup);
        let Some(raw) = raw else { return defaults };
        let mut data = json!(defaults);
        super::overlay(&mut data, raw);
        let mut cfg: Self = serde_json::from_value(data).unwrap_or(defaults);
        cfg.normalize();
        cfg
    }

    pub(super) fn update(input: Value) -> Result<Value, &'static str> {
        let mut cfg: Self = decode(input)?;
        let r = &cfg.data_retention;
        for (days, message) in [
            (
                r.error_log_retention_days,
                "error_log_retention_days must be between 0 and 365",
            ),
            (
                r.minute_metrics_retention_days,
                "minute_metrics_retention_days must be between 0 and 365",
            ),
            (
                r.hourly_metrics_retention_days,
                "hourly_metrics_retention_days must be between 0 and 365",
            ),
        ] {
            if !(0..=365).contains(&days) {
                return Err(message);
            }
        }
        if !(15..=300).contains(&cfg.auto_refresh_interval_seconds) {
            return Err("auto_refresh_interval_seconds must be between 15 and 300");
        }
        cfg.normalize();
        Ok(json!(cfg))
    }
}

pub(crate) async fn records_error(
    db: &mut SqliteConnection,
    count_tokens: bool,
    client_body: &[u8],
) -> Result<bool, sqlx::Error> {
    if !super::monitoring(db).await? {
        return Ok(false);
    }
    let raw = super::read_raw(db, super::Section::Advanced.key()).await?;
    let cfg = Advanced::stored(super::parse(raw.as_deref()), true);
    Ok(!cfg.ignore_error(count_tokens, client_body))
}

pub(crate) async fn quota_defaults(
    db: &mut SqliteConnection,
) -> Result<QuotaDefaults, sqlx::Error> {
    // One indexed lookup per selection, in the same snapshot as the account overrides.
    let raw = super::read_raw(db, super::Section::Advanced.key()).await?;
    // The scheduler only needs the two ratios. Skip unrelated retention and display fields.
    #[derive(Deserialize)]
    struct Snapshot {
        openai_account_quota_auto_pause: Option<QuotaDefaults>,
    }
    Ok(raw
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Snapshot>(raw).ok())
        .and_then(|s| s.openai_account_quota_auto_pause)
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn error_filters_use_only_captured_client_bytes_and_their_decoded_message() {
        let cfg = Advanced::stored(
            Some(
                json!({"ignore_insufficient_balance_errors":true,"ignore_no_available_accounts":true}),
            ),
            true,
        );
        for raw in [
            r#"{"error":{"message":"No Available Accounts"}}"#,
            r#"{"message":"INSUFFICIENT\u0020BALANCE"}"#,
            r#"{"error":{"code":"Invalid_API_Key"}}"#,
            "API_KEY_REQUIRED",
            "Context Canceled",
            "INSUFFICIENT_QUOTA",
        ] {
            assert!(cfg.ignore_error(false, raw.as_bytes()));
        }
        assert!(cfg.ignore_error(true, b"generic"));
        assert!(!cfg.ignore_error(false, b"Service temporarily unavailable"));
        let oversized = format!("{}context canceled", "x".repeat(8192));
        assert!(!cfg.ignore_error(false, oversized.as_bytes()));
        assert!(!cfg.ignore_error(false, br#"{"error":{"code":"invalid\u005fapi_key"}}"#));
    }
}
