//! Operator-only fields. Never flatten stored JSON into a public group, or echo an
//! untyped source object (including nested JSON) back to the browser.
use super::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::collections::BTreeMap;

mod display;
mod pricing;
pub(crate) use display::DisplayPrice;
pub(crate) use pricing::matched;
pub(super) use pricing::normalize;

type Strings = BTreeMap<String, String>;
type Time = chrono::DateTime<chrono::FixedOffset>;
fn zero_time() -> Time {
    chrono::NaiveDate::from_ymd_opt(1, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .fixed_offset()
}
fn no(v: &bool) -> bool {
    !v
}

#[derive(Deserialize, Serialize)]
pub(super) struct Config {
    force_openai_fast: bool,
    force_openai_ultrafast: bool,
    free_openai_fast: bool,
    profit_control_enabled: bool,
    profit_min_margin: Number,
    profit_safety_buffer: Number,
    model_pricing: Option<Vec<Pricing>>,
    model_routing: Option<BTreeMap<String, Vec<String>>>,
    model_routing_enabled: bool,
    default_mapped_model: String,
    messages_dispatch_model_config: Dispatch,
    models_list_config: Models,
    codex_models_manifest_config: Manifest,
}
impl Config {
    pub(super) fn validate(&self) -> Result<()> {
        for p in self.model_pricing.iter().flatten() {
            if !p.valid_efforts() {
                return Err(Error::Data);
            }
        }
        Ok(())
    }
}
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub(crate) struct Dispatch {
    #[serde(skip_serializing_if = "String::is_empty")]
    opus_mapped_model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    sonnet_mapped_model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    haiku_mapped_model: String,
    #[serde(skip_serializing_if = "Strings::is_empty")]
    exact_model_mappings: Strings,
}
impl Dispatch {
    pub(crate) fn resolve(&self, requested: &str) -> Option<String> {
        let requested = requested.trim();
        if let Some(target) = self
            .exact_model_mappings
            .get(requested)
            .filter(|v| !v.trim().is_empty())
        {
            return Some(crate::accounts::model_names::compat_requested_model(target));
        }
        let family = requested.to_ascii_lowercase();
        if !family.starts_with("claude") {
            return None;
        }
        [
            ("opus", &self.opus_mapped_model, "gpt-5.6-sol"),
            ("sonnet", &self.sonnet_mapped_model, "gpt-5.3-codex"),
            ("haiku", &self.haiku_mapped_model, "gpt-5.6-luna"),
        ]
        .into_iter()
        .find(|(name, _, _)| family.contains(name))
        .map(|(_, target, default)| {
            crate::accounts::model_names::compat_requested_model(if target.trim().is_empty() {
                default
            } else {
                target
            })
        })
    }
}
#[cfg(test)]
mod messages_dispatch_tests {
    use super::Dispatch;
    #[test]
    fn defaults_match_claude_families_and_exact_names_are_case_sensitive() {
        let cfg: Dispatch = serde_json::from_value(
            serde_json::json!({"exact_model_mappings":{"custom":"gpt-4.1"}}),
        )
        .unwrap();
        for (name, expected) in [
            (" CLAUDE-haiku-4 ", Some("gpt-5.6-luna")),
            ("Claude-Opus", Some("gpt-5.6-sol")),
            ("claude-sonnet", Some("gpt-5.3-codex")),
            ("custom", Some("gpt-4.1")),
            ("Custom", None),
            ("other-opus", None),
        ] {
            assert_eq!(cfg.resolve(name).as_deref(), expected);
        }
    }
}

#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub(super) struct Models {
    enabled: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    models: Vec<String>,
}
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
struct Manifest {
    enabled: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    account_ids: Vec<String>,
    #[serde(skip_serializing_if = "no")]
    fallback_to_scheduler: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Pricing {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    channel_id: String,
    #[serde(default)]
    platform: String,
    pub(crate) models: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) billing_mode: String,
    #[serde(flatten)]
    pub(crate) units: UnitPrices,
    pub(crate) image_input_price: Option<Number>,
    pub(crate) image_cache_read_price: Option<Number>,
    pub(crate) image_output_price: Option<Number>,
    pub(crate) reasoning_effort_multipliers: Option<BTreeMap<String, Number>>,
    // Unlike unknown extension keys, the retired scalar is rejected even when null.
    #[serde(
        default,
        rename = "max_reasoning_effort_multiplier",
        deserialize_with = "present",
        skip_serializing
    )]
    retired_effort: bool,
    intervals: Option<Vec<Interval>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time_pricing: Option<TimePricing>,
    #[serde(default = "zero_time")]
    created_at: Time,
    #[serde(default = "zero_time")]
    updated_at: Time,
}
#[derive(Clone, Default, Deserialize, Serialize)]
pub(crate) struct UnitPrices {
    pub(crate) input_price: Option<Number>,
    pub(crate) output_price: Option<Number>,
    pub(crate) cache_write_price: Option<Number>,
    pub(crate) cache_write_1h_price: Option<Number>,
    pub(crate) cache_write_12h_price: Option<Number>,
    pub(crate) cache_read_price: Option<Number>,
    pub(crate) per_request_price: Option<Number>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Interval {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pricing_id: String,
    #[serde(default)]
    min_tokens: i64,
    max_tokens: Option<i64>,
    #[serde(default)]
    tier_label: String,
    #[serde(flatten)]
    units: UnitPrices,
    #[serde(default)]
    sort_order: i64,
    #[serde(default = "zero_time")]
    created_at: Time,
    #[serde(default = "zero_time")]
    updated_at: Time,
}
#[derive(Clone, Deserialize, Serialize)]
struct TimePricing {
    #[serde(default)]
    timezone: String,
    periods: Option<Vec<Period>>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Period {
    #[serde(default)]
    start_time: String,
    #[serde(default)]
    end_time: String,
    #[serde(default = "zero")]
    multiplier: Number,
}
fn zero() -> Number {
    0.into()
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| true)
}

mod channel;
