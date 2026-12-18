use super::{Error, INVALID, Result};
use crate::groups::ModelPricing;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(super) type Mapping = BTreeMap<String, BTreeMap<String, String>>;
#[derive(Default, Deserialize)]
pub(super) struct Patch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub group_ids: Option<Vec<String>>,
    billing_model_source: Option<String>,
    features: Option<String>,
    features_config: Option<Map<String, Value>>,
    restrict_models: Option<bool>,
    model_mapping: Option<Mapping>,
    model_pricing: Option<Vec<Value>>,
    apply_pricing_to_account_stats: Option<bool>,
    account_stats_pricing_rules: Option<Vec<RuleInput>>,
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Config {
    billing_model_source: String,
    features: String,
    features_config: Map<String, Value>,
    restrict_models: bool,
    model_mapping: Mapping,
    model_pricing: Vec<Value>,
    apply_pricing_to_account_stats: bool,
    account_stats_pricing_rules: Vec<StatsRule>,
}
#[derive(Deserialize, Serialize)]
pub(super) struct StatsRule<T = Value> {
    id: String,
    name: String,
    group_ids: Vec<String>,
    account_ids: Vec<String>,
    pricing: Vec<T>,
}
#[derive(Deserialize)]
struct RuleInput {
    name: Option<String>,
    group_ids: Option<Vec<String>>,
    account_ids: Option<Vec<String>>,
    pricing: Option<Vec<Value>>,
}

impl Config {
    pub fn apply(&mut self, patch: Patch) -> Result<()> {
        let invalid_price = |price: &Value| {
            price["platform"]
                .as_str()
                .is_some_and(|p| !p.is_empty() && !crate::accounts::managed_platform(p))
        };
        if patch
            .model_mapping
            .as_ref()
            .is_some_and(|m| m.keys().any(|p| !crate::accounts::managed_platform(p)))
            || patch.model_pricing.iter().flatten().any(invalid_price)
            || patch
                .account_stats_pricing_rules
                .iter()
                .flatten()
                .flat_map(|r| r.pricing.iter().flatten())
                .any(invalid_price)
        {
            return Err(bad(
                "UNSUPPORTED_PLATFORM",
                "Only OpenAI channels are supported",
            ));
        }
        if let Some(source) = patch.billing_model_source.filter(|s| !s.is_empty()) {
            if !matches!(
                source.as_str(),
                "requested" | "upstream" | "channel_mapped" | "response_model"
            ) {
                return Err(INVALID);
            }
            self.billing_model_source = source;
        }
        if self.billing_model_source.is_empty() {
            self.billing_model_source = "channel_mapped".into();
        }
        if let Some(v) = patch.features {
            self.features = v;
        }
        if let Some(v) = patch.restrict_models {
            self.restrict_models = v;
        }
        if let Some(v) = patch.apply_pricing_to_account_stats {
            self.apply_pricing_to_account_stats = v;
        }
        if let Some(mut incoming) = patch.features_config {
            let key = "web_search_emulation";
            if let Some(old) = self
                .features_config
                .get(key)
                .and_then(Value::as_object)
                .filter(|m| !m.is_empty())
            {
                match incoming.get_mut(key) {
                    Some(Value::Object(dims)) if !dims.is_empty() => {
                        for (k, v) in old {
                            dims.entry(k).or_insert_with(|| v.clone());
                        }
                    }
                    None => {
                        incoming.insert(key.into(), json!(old));
                    }
                    _ => (),
                }
            }
            self.features_config = incoming;
        }
        // The upstream repository replaces nested records on every update.
        self.model_pricing = cards(
            patch
                .model_pricing
                .unwrap_or_else(|| std::mem::take(&mut self.model_pricing)),
            false,
        )?;
        if let Some(m) = patch.model_mapping {
            for dims in m.values() {
                if overlap(dims.keys().map(|s| pattern(s, false)).collect()) {
                    return Err(bad(
                        "MAPPING_PATTERN_CONFLICT",
                        "mapping source patterns overlap",
                    ));
                }
            }
            self.model_mapping = m;
        }
        let rules = match patch.account_stats_pricing_rules {
            Some(incoming) => incoming,
            None => std::mem::take(&mut self.account_stats_pricing_rules)
                .into_iter()
                .map(|r| RuleInput {
                    name: Some(r.name),
                    group_ids: Some(r.group_ids),
                    account_ids: Some(r.account_ids),
                    pricing: Some(r.pricing),
                })
                .collect(),
        };
        self.account_stats_pricing_rules = rules
            .into_iter()
            .map(RuleInput::normalize)
            .collect::<Result<_>>()?;
        Ok(())
    }

    pub fn response(&self) -> Value {
        let mut v = json!(self);
        // Stored statistics rules may use an empty platform to match all platforms.
        // The upstream management DTO applies its display defaults to both price lists.
        fn display_defaults(price: &mut Value) {
            if price["platform"] == "" {
                price["platform"] = json!("openai");
            }
            if price["billing_mode"] == "" {
                price["billing_mode"] = json!("token");
            }
            if price["models"].is_null() {
                price["models"] = json!([]);
            }
        }
        for price in v["model_pricing"].as_array_mut().unwrap() {
            display_defaults(price);
        }
        for rule in v["account_stats_pricing_rules"].as_array_mut().unwrap() {
            for price in rule["pricing"].as_array_mut().unwrap() {
                display_defaults(price);
            }
        }
        v
    }

    // Until the data plane consumes these options, the editor can stage them on a
    // detached or disabled channel. Publishing cannot silently change its quoted price.
    pub fn needs_runtime(&self) -> bool {
        !matches!(
            self.billing_model_source.as_str(),
            "channel_mapped" | "requested" | "upstream" | "response_model"
        ) || self.model_mapping.iter().any(|(platform, mappings)| {
            !matches!(
                platform.as_str(),
                "openai" | "anthropic" | "grok" | "gemini" | "antigravity" | "typesafe"
            ) && !crate::accounts::is_cn_or_opencode(platform)
                && !mappings.is_empty()
        }) || self
            .features_config
            .get("web_search_emulation")
            .and_then(Value::as_object)
            .is_some_and(|platforms| {
                platforms.iter().any(|(platform, enabled)| {
                    // Only the Anthropic Messages forwarder intercepts searches in
                    // the pinned server. The form also stores the other platform
                    // preferences, including the legacy Command Code dimension.
                    enabled == true
                        && !matches!(
                            platform.as_str(),
                            "anthropic"
                                | "openai"
                                | "opencode_go"
                                | "minimax"
                                | "zhipu"
                                | "command_code"
                        )
                })
            })
    }
}

fn bad(code: &'static str, message: &'static str) -> Error {
    Error::Http(StatusCode::BAD_REQUEST, code, message)
}
impl RuleInput {
    fn normalize(self) -> Result<StatsRule> {
        let group_ids = canonical_ids(self.group_ids.unwrap_or_default())?;
        let account_ids = canonical_ids(self.account_ids.unwrap_or_default())?;
        if group_ids.is_empty() && account_ids.is_empty() {
            return Err(bad(
                "PRICING_RULE_EMPTY_SCOPE",
                "pricing rule must have at least one group or account",
            ));
        }
        let pricing = self.pricing.filter(|p| !p.is_empty()).ok_or_else(|| {
            bad(
                "PRICING_RULE_EMPTY_PRICING",
                "pricing rule must have at least one pricing entry",
            )
        })?;
        Ok(StatsRule {
            id: uuid::Uuid::now_v7().to_string(),
            name: self.name.unwrap_or_default(),
            group_ids,
            account_ids,
            pricing: cards(pricing, true)?,
        })
    }
}
pub fn canonical_ids(ids: Vec<String>) -> Result<Vec<String>> {
    ids.into_iter()
        .map(|s| {
            uuid::Uuid::parse_str(s.trim())
                .map(|id| id.to_string())
                .map_err(|_| INVALID)
        })
        .collect()
}
fn normalized_price_name(s: &str) -> String {
    let lower = s.trim().to_lowercase();
    if lower.starts_with("claude-") {
        lower.replace('.', "-")
    } else {
        lower
    }
}
fn pattern(value: &str, pricing: bool) -> (String, bool) {
    let prefix = value.strip_suffix('*');
    let raw = prefix.unwrap_or(value);
    (
        if pricing {
            normalized_price_name(raw)
        } else {
            raw.to_lowercase()
        },
        prefix.is_some(),
    )
}
fn overlap(mut patterns: Vec<(String, bool)>) -> bool {
    patterns.sort_unstable();
    patterns
        .windows(2)
        .any(|w| w[0].0 == w[1].0 || (w[0].1 && w[1].0.starts_with(&w[0].0)))
}
fn cards(raw: Vec<Value>, stats: bool) -> Result<Vec<Value>> {
    let mut patterns = BTreeMap::<String, Vec<_>>::new();
    let mut entries = Vec::with_capacity(raw.len());
    for mut v in raw {
        // These group persistence fields aren't part of the channel request DTO.
        let obj = v.as_object_mut().ok_or(INVALID)?;
        for k in [
            "id",
            "channel_id",
            "created_at",
            "updated_at",
            "max_reasoning_effort_multiplier",
        ] {
            obj.remove(k);
        }
        for iv in obj
            .get_mut("intervals")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let obj = iv.as_object_mut().ok_or(INVALID)?;
            for k in ["id", "pricing_id", "created_at", "updated_at"] {
                obj.remove(k);
            }
        }
        let mut price: ModelPricing = serde_json::from_value(v).map_err(|_| INVALID)?;
        price.channel_defaults(stats);
        patterns
            .entry(price.channel_platform().to_owned())
            .or_default()
            .extend(price.models.iter().flatten().map(|m| pattern(m, true)));
        entries.push(price);
    }
    if patterns.into_values().any(overlap) {
        return Err(bad(
            "MODEL_PATTERN_CONFLICT",
            "model patterns overlap within a platform",
        ));
    }
    let mut cards = Vec::with_capacity(entries.len());
    for p in entries {
        p.validate_channel_price(stats).map_err(Error::Pricing)?;
        cards.push(p.channel_card(stats).map_err(Error::Pricing)?);
    }
    cards.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(cards)
}

pub(super) fn platform_price<'a>(
    prices: &'a [ModelPricing],
    platform: &str,
    model: &str,
) -> Option<&'a ModelPricing> {
    let model = normalized_price_name(model);
    let mut wildcard = None;
    for price in prices.iter().filter(|p| p.channel_platform() == platform) {
        for spelling in price.models.iter().flatten() {
            if let Some(prefix) = spelling.strip_suffix('*') {
                if wildcard.is_none() && model.starts_with(&normalized_price_name(prefix)) {
                    wildcard = Some(price);
                }
            } else if normalized_price_name(spelling) == model {
                return Some(price);
            }
        }
    }
    wildcard
}

impl super::BillingChannel {
    pub(crate) fn price(&self, platform: &str, model: &str) -> Option<&ModelPricing> {
        let lookup = |model: &str| platform_price(&self.prices, platform, model);
        lookup(model).or_else(|| {
            let canonical = crate::accounts::model_names::codex_model(model);
            (platform == "openai" && canonical != model)
                .then(|| lookup(canonical))
                .flatten()
        })
    }

    pub(crate) fn account_price(
        &self,
        account: &str,
        group: Option<&str>,
        model: &str,
    ) -> Option<&ModelPricing> {
        let platform = self.group_platform.as_str();
        let model = model.to_lowercase();
        self.stats_rules
            .iter()
            .filter(|rule| {
                rule.account_ids.iter().any(|id| id == account)
                    || rule.group_ids.iter().any(|id| Some(id.as_str()) == group)
            })
            .find_map(|rule| {
                let mut wildcard = None;
                for price in &rule.pricing {
                    let configured = price.channel_platform();
                    if !platform.is_empty() && !configured.is_empty() && platform != configured {
                        continue;
                    }
                    for pattern in price.models.iter().flatten() {
                        let spelling = pattern.to_lowercase();
                        if spelling == model {
                            return Some(price);
                        }
                        if wildcard.is_none()
                            && spelling
                                .strip_suffix('*')
                                .is_some_and(|prefix| model.starts_with(prefix))
                        {
                            wildcard = Some(price);
                        }
                    }
                }
                wildcard
            })
    }
}

impl crate::Store {
    /// Validate the persisted representation with the editor and billing readers.
    /// Historical prices are never sent through the editor's replacement logic.
    pub fn can_read_legacy_channel(raw: &str) -> bool {
        let Ok(config) = serde_json::from_str::<Config>(raw) else {
            return false;
        };
        config
            .model_pricing
            .into_iter()
            .chain(
                config
                    .account_stats_pricing_rules
                    .into_iter()
                    .flat_map(|rule| rule.pricing),
            )
            .all(|card| serde_json::from_value::<ModelPricing>(card).is_ok())
    }
}
