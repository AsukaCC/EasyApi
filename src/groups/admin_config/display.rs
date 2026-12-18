use super::{Pricing, UnitPrices};
use serde::Serialize;
use serde_json::Number;
use std::collections::BTreeMap;

// Public prices contain no operator IDs, accounting rules or internal timestamps.
#[derive(Clone, Default, Serialize)]
pub(crate) struct DisplayPrice {
    pub billing_mode: String,
    #[serde(flatten)]
    pub units: UnitPrices,
    image_input_price: Option<Number>,
    image_cache_read_price: Option<Number>,
    pub image_output_price: Option<Number>,
    reasoning_effort_multipliers: Option<BTreeMap<String, Number>>,
    intervals: Vec<DisplayInterval>,
}

#[derive(Clone, Default, Serialize)]
struct DisplayInterval {
    min_tokens: i64,
    max_tokens: Option<i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    tier_label: String,
    #[serde(flatten)]
    units: UnitPrices,
}

impl DisplayPrice {
    pub(crate) fn needs_catalog(&self) -> bool {
        self.units.values().next().is_none()
            && self.image_output_price.is_none()
            && self
                .intervals
                .iter()
                .all(|i| i.units.values().next().is_none())
    }
    pub(crate) fn apply_image_prices(&mut self, tiers: &[Option<Number>; 3]) {
        if self.billing_mode != "image" || tiers.iter().all(Option::is_none) {
            return;
        }
        self.intervals = ["1K", "2K", "4K"]
            .into_iter()
            .zip(tiers)
            .filter_map(|(label, group)| {
                let price = group
                    .as_ref()
                    .or_else(|| {
                        self.intervals
                            .iter()
                            .filter(|i| i.tier_label == label)
                            .find_map(|i| i.units.per_request_price.as_ref())
                    })
                    .or(self.units.per_request_price.as_ref())?;
                Some(DisplayInterval {
                    tier_label: label.into(),
                    units: UnitPrices {
                        per_request_price: Some(price.clone()),
                        ..Default::default()
                    },
                    ..Default::default()
                })
            })
            .collect();
    }
    pub(crate) fn catalog(
        mode: String,
        units: UnitPrices,
        image_output_price: Option<Number>,
    ) -> Self {
        Self {
            billing_mode: mode,
            units,
            image_output_price,
            ..Default::default()
        }
    }
}

impl Pricing {
    pub(crate) fn display_price(&self) -> DisplayPrice {
        DisplayPrice {
            billing_mode: if self.billing_mode.is_empty() {
                "token".into()
            } else {
                self.billing_mode.clone()
            },
            units: self.units.clone(),
            image_input_price: self.image_input_price.clone(),
            image_cache_read_price: self.image_cache_read_price.clone(),
            image_output_price: self.image_output_price.clone(),
            reasoning_effort_multipliers: self.reasoning_effort_multipliers.clone(),
            intervals: self
                .intervals
                .iter()
                .flatten()
                .map(|i| DisplayInterval {
                    min_tokens: i.min_tokens,
                    max_tokens: i.max_tokens,
                    tier_label: i.tier_label.clone(),
                    units: i.units.clone(),
                })
                .collect(),
        }
    }
}
