//! Long-context tiers from the instance price document.
use super::Document;
use bigdecimal::BigDecimal as Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct LongContext {
    pub(crate) threshold: u64,
    pub(crate) inclusive: bool,
    pub(crate) input: Decimal,
    pub(crate) output: Decimal,
}

impl LongContext {
    pub(crate) fn applies(&self, tokens: u64) -> bool {
        tokens > self.threshold || tokens == self.threshold && self.inclusive
    }

    pub(super) fn parse(fields: &Document, provider: &str) -> Option<Self> {
        let price = |key: &str| {
            fields
                .get(key)?
                .as_number()?
                .as_str()
                .parse::<Decimal>()
                .ok()
        };
        let threshold_key = "long_context_input_token_threshold";
        let input_key = "long_context_input_cost_multiplier";
        let output_key = "long_context_output_cost_multiplier";
        let (threshold, input, output) = if [threshold_key, input_key, output_key]
            .iter()
            .any(|key| fields.get(*key).is_some_and(|v| !v.is_null()))
        {
            let multiplier = |key| price(key).filter(|v| v > 0).unwrap_or_else(|| 1.into());
            (
                fields.get(threshold_key)?.as_u64()?,
                multiplier(input_key),
                multiplier(output_key),
            )
        } else {
            let mut tiers = BTreeMap::<u64, [Option<Decimal>; 2]>::new();
            for (key, v) in fields {
                let Some((side, suffix)) = key.split_once("_cost_per_token_above_") else {
                    continue;
                };
                let index = match side {
                    "input" => 0,
                    "output" => 1,
                    _ => continue,
                };
                let Some(limit) = suffix
                    .strip_suffix("k_tokens")
                    .and_then(|s| s.parse::<u64>().ok())
                    .and_then(|v| v.checked_mul(1000))
                    .filter(|v| *v > 0)
                else {
                    continue;
                };
                let Some(n) = v
                    .as_number()
                    .filter(|n| n.as_f64().is_some())
                    .and_then(|n| n.as_str().parse::<Decimal>().ok())
                    .filter(|d| d > 0 && d.fractional_digit_count().unsigned_abs() <= 4096)
                else {
                    continue;
                };
                tiers.entry(limit).or_default()[index] = Some(n);
            }
            let (limit, [i, o]) = tiers.pop_first()?;
            let ratio = |above: Option<Decimal>, key| match (above, price(key).filter(|n| n > 0)) {
                (Some(above), Some(base)) => above / base,
                _ => 1.into(),
            };
            (
                limit,
                ratio(i, "input_cost_per_token"),
                ratio(o, "output_cost_per_token"),
            )
        };
        (threshold > 0 && (input > 1 || output > 1)).then_some(Self {
            threshold,
            inclusive: provider.eq_ignore_ascii_case("xai"),
            input,
            output,
        })
    }
}
