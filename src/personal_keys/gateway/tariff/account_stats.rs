//! Frozen unit prices for one upstream account and one native text request.
use super::{Error, HaikuCache, Limits, Result, Tariff, TextTokens, group::decimal};
use crate::groups::{ModelPricing, UnitPrices};
use bigdecimal::{BigDecimal, RoundingMode};
use num_traits::{ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) enum StatsQuote {
    Request(BigDecimal),
    Token { base: Box<Rates>, bands: Vec<Band> },
}

#[derive(Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) struct Band {
    start: u64,
    rates: Rates,
}

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) struct Rates {
    #[serde(default, skip_serializing_if = "Zero::is_zero")]
    image_output: BigDecimal,
    input: BigDecimal,
    output: BigDecimal,
    read: BigDecimal,
    short: BigDecimal,
    long: BigDecimal,
}

fn unit(n: &Option<Number>) -> Result<BigDecimal> {
    n.as_ref()
        .map(decimal)
        .transpose()
        .map(Option::unwrap_or_default)
}

impl Rates {
    fn resolve(u: &UnitPrices, messages: bool, effort: &BigDecimal) -> Result<Self> {
        let short = unit(&u.cache_write_price)? * effort;
        let ttl = if messages {
            &u.cache_write_1h_price
        } else {
            &u.cache_write_12h_price
        };
        let long = ttl
            .as_ref()
            .map(decimal)
            .transpose()?
            .map_or_else(|| short.clone(), |n| n * effort);
        Ok(Self {
            image_output: BigDecimal::zero(),
            input: unit(&u.input_price)? * effort,
            output: unit(&u.output_price)? * effort,
            read: unit(&u.cache_read_price)? * effort,
            short,
            long,
        })
    }
    fn maximum(&self, total: u64, limits: Limits) -> BigDecimal {
        let input = [&self.input, &self.read, &self.short, &self.long]
            .into_iter()
            .max()
            .unwrap();
        let output = if &self.output >= input {
            total.min(limits.output)
        } else {
            total.saturating_sub(limits.input)
        };
        input * BigDecimal::from(total - output) + &self.output * BigDecimal::from(output)
    }
}

fn unavailable() -> Error {
    Error::new(
        503,
        "billing_service_error",
        "Account statistics price exceeds supported range",
    )
}

pub(in crate::personal_keys::gateway) fn units_e10(cost: &BigDecimal) -> Option<i128> {
    let raw = cost
        .with_scale_round(10, RoundingMode::HalfUp)
        .into_bigint_and_scale()
        .0
        .to_i128()?;
    (0..10i128.pow(20)).contains(&raw).then_some(raw)
}

impl StatsQuote {
    pub(in crate::personal_keys::gateway) fn resolve(
        rule: &ModelPricing,
        tariff: Tariff,
        anthropic_ttl: bool,
        target: &str,
        max_output: u64,
        effort: Option<&str>,
        message_images: bool,
    ) -> Result<Self> {
        if matches!(rule.billing_mode.as_str(), "per_request" | "image") {
            let price = unit(&rule.units.per_request_price)?;
            units_e10(&price).ok_or_else(unavailable)?;
            return Ok(Self::Request(price));
        }
        let messages = tariff == Tariff::Messages;
        let limits = if messages {
            let name = super::super::messages::meter_name(target, true);
            let mut limits = super::super::messages::WireModel::parse(name)
                .or_else(|| {
                    super::super::messages::WireModel::parse(
                        super::super::messages::bedrock_meter_name(target),
                    )
                })
                .ok_or_else(unavailable)?
                .limits();
            limits.output = max_output.min(limits.output);
            limits
        } else if matches!(
            tariff,
            Tariff::AlphaSearch { .. } | Tariff::GrokSearch { .. }
        ) {
            Limits {
                input: 0,
                output: 0,
                context: None,
            }
        } else if matches!(
            tariff,
            Tariff::GeminiNative | Tariff::ProviderText | Tariff::Embeddings | Tariff::Images
        ) {
            Limits {
                input: u32::MAX.into(),
                output: u32::MAX.into(),
                context: None,
            }
        } else {
            Tariff::responses(target)
                .and_then(Tariff::limits)
                .ok_or_else(unavailable)?
        };
        let max = limits
            .context
            .unwrap_or(limits.input + limits.output)
            .min(limits.input + limits.output);
        let effort = rule
            .token_effort(target, effort)?
            .unwrap_or_else(|| 1.into());
        // A video card also uses Token arithmetic on the upstream stats path,
        // and its labeled bands can overlap. The first in editor order wins.
        let mut prices = Vec::new();
        let mut events = Vec::new();
        for (lo, hi, units) in rule.price_intervals() {
            let start = u64::try_from(lo).map_err(|_| unavailable())? + 1;
            if start > max {
                continue;
            }
            let idx = prices.len();
            prices.push(Rates::resolve(units, messages || anthropic_ttl, &effort)?);
            events.push((start, idx, true));
            if let Some(hi) = hi.and_then(|v| u64::try_from(v).ok()).filter(|v| *v < max) {
                events.push((hi + 1, idx, false));
            }
        }
        let fallback = prices.len();
        prices.push(Rates::resolve(
            &rule.units,
            messages || anthropic_ttl,
            &effort,
        )?);
        if message_images {
            let p = &mut prices[fallback];
            p.image_output = unit(&rule.image_output_price)? * &effort;
            units_e10(
                &(p.maximum(max, limits) + &p.image_output * BigDecimal::from(limits.output)),
            )
            .ok_or_else(unavailable)?;
        } else if matches!(tariff, Tariff::GeminiNative | Tariff::Images) {
            prices[fallback].image_output = unit(&rule.image_output_price)? * &effort;
            units_e10(&(&prices[fallback].image_output * BigDecimal::from(u32::MAX)))
                .ok_or_else(unavailable)?;
        }
        events.sort_unstable();
        let mut active = BTreeSet::from([fallback]);
        let mut bands = Vec::new();
        let mut current = fallback;
        for changes in events.chunk_by(|a, b| a.0 == b.0) {
            for &(_, idx, enter) in changes {
                if enter {
                    active.insert(idx);
                } else {
                    active.remove(&idx);
                }
            }
            let first = *active.first().unwrap();
            if first != current {
                // Prices are nonnegative. Check the largest reachable total
                // in this band before admitting the request to the provider.
                units_e10(&prices[current].maximum(changes[0].0 - 1, limits))
                    .ok_or_else(unavailable)?;
                bands.push(Band {
                    start: changes[0].0,
                    rates: prices[first].clone(),
                });
                current = first;
            }
        }
        units_e10(&prices[current].maximum(max, limits)).ok_or_else(unavailable)?;
        Ok(Self::Token {
            base: Box::new(prices.swap_remove(fallback)),
            bands,
        })
    }

    pub(in crate::personal_keys::gateway) fn cost(
        &self,
        tokens: TextTokens,
        cache: Option<&HaikuCache>,
    ) -> Option<BigDecimal> {
        self.media_cost(tokens, cache, 1, tokens.images.generated)
    }

    pub(in crate::personal_keys::gateway) fn media_cost(
        &self,
        tokens: TextTokens,
        cache: Option<&HaikuCache>,
        count: u64,
        generated: u32,
    ) -> Option<BigDecimal> {
        let value = match self {
            Self::Request(price) => price * BigDecimal::from(count.max(1)),
            Self::Token { base, bands } => {
                let (read, short, long) = if let Some(cache) = cache {
                    let (short, long) = cache.write_buckets();
                    (i128::from(cache.haiku_read), short, long)
                } else {
                    let w = tokens.writes;
                    let long = if w.one_hour > 0 {
                        w.anthropic_buckets().1
                    } else if u64::from(w.short) + u64::from(w.long) == u64::from(w.total) {
                        i128::from(w.long)
                    } else {
                        0
                    };
                    (i128::from(tokens.cached), i128::from(w.total) - long, long)
                };
                let total =
                    i128::from(tokens.input) + i128::from(tokens.output) + read + short + long;
                let end = bands.partition_point(|b| i128::from(b.start) <= total);
                let p = bands[..end]
                    .last()
                    .map_or(base.as_ref(), |band| &band.rates);
                &p.input * BigDecimal::from(tokens.input)
                    + &p.output
                        * BigDecimal::from(
                            tokens.output.saturating_sub(tokens.images.generated.into()),
                        )
                    + &p.image_output * BigDecimal::from(generated)
                    + &p.read * BigDecimal::from(read)
                    + &p.short * BigDecimal::from(short)
                    + &p.long * BigDecimal::from(long)
            }
        };
        (!value.is_zero()).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personal_keys::gateway::CacheWrites;
    use serde_json::json;

    #[test]
    fn cache_costs_use_the_provider_buckets_and_include_output_in_context() {
        let rule: ModelPricing = serde_json::from_value(json!({
            "output_price": 2,
            "intervals":[{"min_tokens":5,"max_tokens":10,"cache_write_price":3,
                "cache_write_1h_price":7,"cache_write_12h_price":11,"cache_read_price":1}]
        }))
        .unwrap();
        let tokens = TextTokens {
            images: Default::default(),
            input: 1,
            output: 1,
            cached: 2,
            writes: CacheWrites {
                total: 4,
                short: 1,
                long: 3,
                ..Default::default()
            },
        };
        let responses = StatsQuote::resolve(
            &rule,
            Tariff::responses("gpt-4.1-mini").unwrap(),
            false,
            "gpt-4.1-mini",
            10,
            None,
            false,
        )
        .ok()
        .unwrap();
        assert_eq!(responses.cost(tokens, None), Some(38.into()));
        let forwarded = StatsQuote::resolve(
            &rule,
            Tariff::responses("minimax-m3").unwrap(),
            true,
            "minimax-m3",
            10,
            None,
            false,
        )
        .ok()
        .unwrap();
        let native = TextTokens {
            writes: CacheWrites {
                total: 4,
                five_minute: 2,
                one_hour: 6,
                ..Default::default()
            },
            ..tokens
        };
        assert_eq!(forwarded.cost(native, None), Some(26.into()));
        let unknown = TextTokens {
            writes: CacheWrites {
                long: 1,
                ..tokens.writes
            },
            ..tokens
        };
        assert_eq!(responses.cost(unknown, None), Some(14.into()));
        let messages = StatsQuote::resolve(
            &rule,
            Tariff::Messages,
            false,
            "claude-haiku-4-5",
            10,
            None,
            false,
        )
        .ok()
        .unwrap();
        let cache = HaikuCache {
            haiku_read: 2,
            haiku_create: 4,
            haiku_5m: 2,
            haiku_1h: 6,
        };
        assert_eq!(messages.cost(tokens, Some(&cache)), Some(26.into()));
        assert_eq!(
            messages.cost(
                TextTokens {
                    output: 4,
                    ..Default::default()
                },
                Some(&HaikuCache::default())
            ),
            Some(8.into())
        );
    }

    #[test]
    fn stats_precision_is_checked_only_for_reachable_prices() {
        let model = "gpt-4.1-mini";
        let tariff = Tariff::responses(model).unwrap();
        let quote = |max| {
            let rule: ModelPricing = serde_json::from_value(json!({"input_price":9999999999u64,
                "intervals":[{"min_tokens":0,"max_tokens":max,"input_price":0}]}))
            .unwrap();
            StatsQuote::resolve(&rule, tariff, false, model, 1, None, false)
        };
        assert!(quote(2_000_000).is_ok());
        assert!(quote(1_000_000).is_err());
    }
}
