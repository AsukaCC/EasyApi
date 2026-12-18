use crate::accounts::dto::PrivateFields;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

// Decode all known snapshot fields. A type mismatch makes the upstream observation unusable.
#[derive(Deserialize, Serialize)]
pub(in crate::accounts) struct QuotaWindow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) limit: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) remaining: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) reset_unix: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) reset_at: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(in crate::accounts) struct QuotaSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) requests: Option<QuotaWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) tokens: Option<QuotaWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) retry_after_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) subscription_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) entitlement_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) status_code: Option<i64>,
    #[serde(skip_serializing)]
    pub(in crate::accounts) headers: Option<std::collections::HashMap<String, Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) headers_observed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) observation_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) last_probe_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) last_headers_seen_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) plan_from_45_responses: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) plan_from_45_responses_at: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(in crate::accounts) struct BillingProductSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) product: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) usage_percent: Option<f64>,
}

#[derive(Default, Deserialize, Serialize)]
pub(in crate::accounts) struct BillingSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) period_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) usage_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) period_start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) period_end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) product_usage: Option<Vec<Option<BillingProductSummary>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) monthly_limit_cents: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) used_cents: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) included_used_cents: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) billing_period_start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) billing_period_end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) used_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) prepaid_balance: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) monthly_limit: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) monthly_used: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) on_demand_cap: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) on_demand_used: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) top_up_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) is_unified_billing_user: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) status_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) weekly_status_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) monthly_status_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) fetched_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) weekly_updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) monthly_updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) partial: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::accounts) failed_windows: Option<Vec<Option<String>>>,
}

pub(in crate::accounts) fn snapshot<T: DeserializeOwned>(
    fields: &PrivateFields,
    key: &str,
) -> Option<T> {
    let value = fields.extra.as_ref()?.get(key)?;
    value.as_object()?;
    T::deserialize(value).ok()
}
