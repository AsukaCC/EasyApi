use super::{Catalog, Document, family, normalized_name};
use crate::{
    accounts::model_names,
    groups::{DisplayPrice, UnitPrices},
};
use bigdecimal::BigDecimal;
use serde_json::{Number, Value, json};

#[derive(Clone)]
pub(in crate::model_channels) struct Quote {
    units: UnitPrices,
    image_mode: bool,
    image_output: Option<Number>,
    token_prices: bool,
}

fn nonzero(n: Option<&Number>) -> Option<Number> {
    n.filter(|n| n.as_f64().is_some_and(|x| x != 0.)).cloned()
}
impl Quote {
    pub(super) fn from_fields(fields: &Document, token: bool) -> Self {
        let get = |name: &str| nonzero(fields.get(name).and_then(Value::as_number));
        Self {
            units: UnitPrices {
                input_price: get("input_cost_per_token"),
                output_price: get("output_cost_per_token"),
                cache_read_price: get("cache_read_input_token_cost"),
                cache_write_price: get("cache_creation_input_token_cost"),
                cache_write_1h_price: get("cache_creation_input_token_cost_above_1hr"),
                per_request_price: get("output_cost_per_image"),
                ..Default::default()
            },
            token_prices: token,
            image_mode: fields.get("mode").and_then(Value::as_str) == Some("image_generation"),
            image_output: get("output_cost_per_image_token"),
        }
    }
    pub(in crate::model_channels) fn official(&self) -> Value {
        let u = &self.units;
        if !self.token_prices
            || [
                &u.input_price,
                &u.output_price,
                &u.cache_write_price,
                &u.cache_write_1h_price,
                &u.cache_read_price,
            ]
            .iter()
            .all(|p| p.is_none())
        {
            return Value::Null;
        }
        let mut result = json!({"input_price":u.input_price,"output_price":u.output_price,"cache_write_price":u.cache_write_price,"cache_read_price":u.cache_read_price});
        for (field, value) in [
            ("cache_write_1h_price", &u.cache_write_1h_price),
            ("cache_write_12h_price", &u.cache_write_12h_price),
        ] {
            if let Some(n) = value {
                result[field] = json!(n);
            }
        }
        result
    }
    pub(in crate::model_channels) fn display(
        &self,
        existing: Option<&DisplayPrice>,
    ) -> DisplayPrice {
        let mode = existing
            .map(|p| p.billing_mode.as_str())
            .unwrap_or(if self.image_mode { "image" } else { "token" });
        let mut units = self.units.clone();
        if matches!(mode, "image" | "per_request") {
            units = UnitPrices {
                input_price: units.input_price,
                output_price: units.output_price,
                per_request_price: units.per_request_price,
                ..Default::default()
            };
        } else {
            units.per_request_price = None;
        }
        DisplayPrice::catalog(mode.into(), units, self.image_output.clone())
    }
}

impl Catalog {
    pub(crate) fn image_unit_price(&self, model: &str) -> Option<Number> {
        self.quote(model)?.units.per_request_price
    }

    pub(in crate::model_channels) fn quote(&self, model: &str) -> Option<Quote> {
        let raw = model.trim().to_lowercase();
        if raw.is_empty() {
            return None;
        }
        let normalized = normalized_name(&raw);
        let mut quote = if let Some(entry) = self.identified(&raw, &normalized) {
            entry.quote.clone()
        } else {
            let p = family::catalog_family(self, &normalized)?;
            Quote {
                units: UnitPrices {
                    input_price: nonzero(Some(&p.input)),
                    output_price: nonzero(Some(&p.output)),
                    cache_read_price: nonzero(Some(&p.read)),
                    cache_write_price: nonzero(Some(&p.five_minute_write)),
                    cache_write_1h_price: nonzero(p.hour_write.as_ref()),
                    ..Default::default()
                },
                image_output: nonzero(Some(&p.image_output)),
                image_mode: normalized.starts_with("gpt-image-"),
                token_prices: true,
            }
        };
        let canonical = model_names::codex_model(&raw);
        if matches!(canonical, "gpt-5.6-sol" | "gpt-5.6-terra" | "gpt-5.6-luna")
            || model_names::gpt6_model(canonical)
        {
            let input = quote
                .units
                .input_price
                .as_ref()
                .map_or("0", Number::as_str)
                .parse::<BigDecimal>()
                .ok()?;
            quote.units.cache_write_12h_price = (input * BigDecimal::new(25.into(), 1))
                .to_string()
                .parse()
                .ok();
        }
        Some(quote)
    }
}
