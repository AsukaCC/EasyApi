use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::collections::BTreeMap;

fn zero() -> Number {
    0.into()
}
fn one() -> Number {
    1.into()
}
fn yes() -> bool {
    true
}
fn downgrade() -> String {
    "downgrade".into()
}
#[derive(Serialize, Deserialize)]
pub(super) struct Mapping {
    #[serde(default, deserialize_with = "crate::proxies::null_default")]
    from: String,
    #[serde(default, deserialize_with = "crate::proxies::null_default")]
    to: String,
    #[serde(
        default,
        deserialize_with = "crate::proxies::null_default",
        skip_serializing_if = "String::is_empty"
    )]
    match_type: String,
    #[serde(
        default,
        deserialize_with = "crate::proxies::null_default",
        skip_serializing_if = "String::is_empty"
    )]
    model: String,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Discount {
    #[serde(default, skip_serializing)]
    pub levels: Option<Vec<i64>>,
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub apply_user_multiplier: bool,
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "crate::proxies::null_default"
    )]
    pub model: String,
    #[serde(default)]
    pub start_at: String,
    #[serde(default)]
    pub end_at: String,
    #[serde(default = "zero")]
    pub activation_spend: Number,
    #[serde(default = "zero")]
    pub discount_coefficient: Number,
    #[serde(default = "zero", skip_serializing)]
    pub multiplier: Number,
    #[serde(default = "zero")]
    pub personal_quota_amount: Number,
    #[serde(default = "zero")]
    pub shared_quota_amount: Number,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub timezone: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start_time: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub end_time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_amount: Option<Number>,
}
pub(super) fn positive(n: &Number) -> bool {
    !n.as_str().starts_with('-') && nonzero(n)
}

pub(super) fn nonzero(n: &Number) -> bool {
    n.as_str()
        .split(['e', 'E'])
        .next()
        .unwrap_or("")
        .bytes()
        .any(|b| matches!(b, b'1'..=b'9'))
}

impl Discount {
    pub(super) fn personal_quota(&self) -> Option<&Number> {
        [&self.personal_quota_amount, &self.shared_quota_amount]
            .into_iter()
            .find(|n| positive(n))
    }

    // The original form reads personal_quota_amount first, even if it is zero.
    // Project pre-263 rows with the same per-user limit that dispatch will use.
    pub(super) fn project_legacy(&mut self) {
        if !nonzero(&self.discount_coefficient) {
            self.discount_coefficient = self.multiplier.clone();
        }
        self.personal_quota_amount = self.personal_quota().cloned().unwrap_or_else(zero);
        self.shared_quota_amount = 0.into();
    }
}

// Only this allowlist is serialized, including for administrators visiting their own /keys.
#[derive(Serialize, Deserialize)]
pub(super) struct Config {
    #[serde(default)]
    pub level_rate_multipliers: BTreeMap<String, Number>,
    #[serde(default)]
    pub dynamic_rate_rules: Vec<Discount>,
    pub daily_limit_usd: Option<Number>,
    pub weekly_limit_usd: Option<Number>,
    pub monthly_limit_usd: Option<Number>,
    #[serde(default = "yes")]
    long_context_pricing_enabled: bool,
    #[serde(default)]
    allow_image_generation: bool,
    #[serde(default)]
    image_count_billing: bool,
    #[serde(default)]
    pub(super) image_rate_independent: bool,
    #[serde(default = "one")]
    pub(super) image_rate_multiplier: Number,
    #[serde(default)]
    video_rate_independent: bool,
    #[serde(default = "one")]
    video_rate_multiplier: Number,
    #[serde(default)]
    pub(super) peak_rate_enabled: bool,
    #[serde(default)]
    pub(super) peak_start: String,
    #[serde(default)]
    pub(super) peak_end: String,
    #[serde(default = "one")]
    pub(super) peak_rate_multiplier: Number,
    pub(super) image_price_1k: Option<Number>,
    pub(super) image_price_2k: Option<Number>,
    pub(super) image_price_4k: Option<Number>,
    video_price_480p: Option<Number>,
    video_price_720p: Option<Number>,
    video_price_1080p: Option<Number>,
    #[serde(default, skip_serializing_if = "VideoPrices::is_empty")]
    video_model_prices: VideoPrices,
    web_search_price_per_call: Option<Number>,
    search_price_per_1k: Option<Number>,
    audio_realtime_price_per_min: Option<Number>,
    audio_tts_price_per_million_chars: Option<Number>,
    audio_stt_price_per_hour: Option<Number>,
    #[serde(default)]
    claude_code_only: bool,
    fallback_group_id: Option<String>,
    fallback_group_id_on_invalid_request: Option<String>,
    #[serde(default)]
    allow_messages_dispatch: bool,
    #[serde(default)]
    allow_live: bool,
    #[serde(default)]
    ccs_codex_ws_enabled: bool,
    #[serde(default)]
    require_oauth_only: bool,
    #[serde(default)]
    require_privacy_set: bool,
    #[serde(default)]
    rpm_limit: i64,
    #[serde(default)]
    max_reasoning_effort: String,
    #[serde(default = "downgrade")]
    max_reasoning_effort_over_limit: String,
    #[serde(default)]
    reasoning_effort_mappings: Vec<Mapping>,
}

type RawVideoPrices = BTreeMap<String, Option<BTreeMap<String, Option<Number>>>>;

#[derive(Default, Serialize, Deserialize)]
#[serde(try_from = "Option<RawVideoPrices>")]
pub(super) struct VideoPrices(BTreeMap<String, BTreeMap<String, Number>>);

impl VideoPrices {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(crate) fn video_family(raw: &str) -> String {
    let name = raw.trim().to_lowercase();
    let model = ["xai/", "x-ai/", "grok/"]
        .into_iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(&name)
        .trim();
    match model {
        "" | "grok-imagine-video-preview" | "grok-video" | "grok-video-latest" => {
            "grok-imagine-video"
        }
        s if s.starts_with("grok-imagine-video-1.5") => "grok-imagine-video-1.5",
        s if s.starts_with("grok-imagine-video-") || s == "grok-imagine-video" => s,
        s if s.contains("video-1.5") => "grok-imagine-video-1.5",
        _ => name.as_str(),
    }
    .to_owned()
}
pub(crate) fn video_resolution(tier: &str) -> Option<&'static str> {
    match tier.trim().to_ascii_lowercase().as_str() {
        "480" | "480p" | "sd" => Some("480p"),
        "720" | "720p" | "hd" => Some("720p"),
        "1080" | "1080p" | "fhd" | "full-hd" | "full_hd" => Some("1080p"),
        _ => None,
    }
}
impl TryFrom<Option<RawVideoPrices>> for VideoPrices {
    type Error = &'static str;

    fn try_from(raw: Option<RawVideoPrices>) -> Result<Self, Self::Error> {
        let mut out = Self::default();
        // Several aliases may target the same tier. Upstream walks both maps in byte order.
        for (name, prices) in raw.unwrap_or_default() {
            let name_empty = name.is_empty();
            let family = video_family(&name);
            for (tier, price) in prices.unwrap_or_default() {
                let mut price = price.unwrap_or_else(zero);
                // The old HTTP decoder bound a float64. Keep the accepted decimal itself for storage.
                let bound = price
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("video price out of range")?;
                if name_empty || bound < 0.0 {
                    continue;
                }
                if bound == 0.0 {
                    price = zero();
                }
                let Some(key) = video_resolution(&tier) else {
                    continue;
                };
                out.0
                    .entry(family.clone())
                    .or_default()
                    .insert(key.to_owned(), price);
            }
        }
        Ok(out)
    }
}
