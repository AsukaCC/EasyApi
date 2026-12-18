use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Window {
    #[serde(default)]
    pub(super) used_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reset_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) reset_text: String,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Model {
    pub(super) model: String,
    pub(super) window: String,
    pub(super) requests: i64,
}
#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Data {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) plan: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) five_hour: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) seven_day: Option<Window>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) balance: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) models: Vec<Model>,
}
fn year_one() -> DateTime<Utc> {
    DateTime::from_timestamp(-62135596800, 0).expect("year one")
}
fn zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Snapshot {
    pub(super) status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) data: Option<Data>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) fetched_at: Option<DateTime<Utc>>,
    #[serde(default = "year_one")]
    pub(super) last_attempt_at: DateTime<Utc>,
    #[serde(default = "year_one")]
    pub(super) next_refresh_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) failure_count: i64,
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) http_status: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) last_error: String,
}
impl Snapshot {
    pub(super) fn read(raw: &Value) -> Option<Self> {
        let mut snapshot = Self::deserialize(raw).ok()?;
        if !matches!(snapshot.status.as_str(), "ok" | "unauthorized" | "failed") {
            return None;
        }
        if !matches!(
            snapshot.last_error.as_str(),
            "request_failed"
                | "empty_response"
                | "response_host_mismatch"
                | "redirect_blocked"
                | "unauthorized"
                | "http_error"
                | "response_read_failed"
                | "response_too_large"
                | "invalid_html"
        ) {
            snapshot.last_error.clear()
        }
        Some(snapshot)
    }
}
