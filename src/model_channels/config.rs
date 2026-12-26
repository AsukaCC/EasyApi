use crate::groups::ModelPricing;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub(super) type Mapping = BTreeMap<String, BTreeMap<String, String>>;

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

fn normalized_price_name(s: &str) -> String {
    let lower = s.trim().to_lowercase();
    if lower.starts_with("claude-") {
        lower.replace('.', "-")
    } else {
        lower
    }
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
