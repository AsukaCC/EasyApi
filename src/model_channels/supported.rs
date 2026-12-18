use super::{Catalog, config::Mapping};
use crate::{
    accounts::dispatch,
    groups::{DisplayPrice, ModelPricing},
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Channel {
    model_mapping: Option<Mapping>,
    model_pricing: Option<Vec<ModelPricing>>,
}

pub(super) struct Model {
    pub(super) name: String,
    pub(super) platform: String,
    pub(super) pricing: Option<DisplayPrice>,
    pub(super) official: Value,
}

impl Channel {
    pub(super) fn supported(&self, catalog: &Catalog) -> Vec<Model> {
        let mut cards = BTreeMap::new();
        for card in self.model_pricing.iter().flatten() {
            for name in card.models.iter().flatten().filter(|n| !n.ends_with('*')) {
                cards
                    .entry((card.channel_platform(), name.to_lowercase()))
                    .or_insert((name.as_str(), card));
            }
        }
        let mut candidates = BTreeMap::new();
        for (platform, map) in self.model_mapping.iter().flatten() {
            // Concrete pricing records are added below, including every candidate
            // expanded by wildcard sources. Exact aliases take precedence over that pass.
            for (source, target) in map.iter().filter(|(s, _)| !s.ends_with('*')) {
                let key = (platform.as_str(), source.to_lowercase());
                let display = cards.get(&key).map_or(source.as_str(), |(name, _)| *name);
                let lookup = if target.is_empty() || target.ends_with('*') {
                    source
                } else {
                    target
                };
                let price = cards
                    .get(&(platform.as_str(), lookup.to_lowercase()))
                    .map(|(_, p)| *p);
                candidates.entry(key).or_insert((display, price));
            }
        }
        for (key, (name, card)) in cards {
            candidates.entry(key).or_insert((name, Some(card)));
        }
        let mut models = Vec::new();
        for ((platform, _), (name, card)) in candidates {
            let target = self
                .model_mapping
                .as_ref()
                .and_then(|m| m.get(platform))
                .and_then(|m| dispatch::mapped(m, name));
            if dispatch::retired(name) || target.is_some_and(dispatch::retired) {
                continue;
            }
            let quote = catalog.quote(name);
            let mut pricing = card.map(ModelPricing::display_price);
            if pricing.as_ref().is_none_or(DisplayPrice::needs_catalog)
                && let Some(q) = &quote
            {
                pricing = Some(q.display(pricing.as_ref()));
            }
            models.push(Model {
                name: name.into(),
                platform: platform.into(),
                pricing,
                official: quote.map_or(Value::Null, |q| q.official()),
            });
        }
        models.sort_by(|a, b| (&a.name, &a.platform).cmp(&(&b.name, &b.platform)));
        models
    }
}
