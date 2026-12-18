//! A native text turn is one request. Reported input, including cache
//! reads and writes, chooses the first (min, max] context tier in editor order.
use super::group::{amount, decimal};
use super::{Result, TextTokens};
use crate::{groups::ModelPricing, wallet::Amount};
use bigdecimal::BigDecimal;
use num_traits::Zero;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
struct Tier {
    min: i64,
    max: Option<i64>,
    price: BigDecimal,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum MediaMode {
    Image,
    Video,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RequestQuote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media_mode: Option<MediaMode>,
    default: BigDecimal,
    tiers: Vec<Tier>,
    effort_multiplier: Option<BigDecimal>,
}

impl RequestQuote {
    pub(super) fn flat(default: BigDecimal) -> Self {
        Self {
            media_mode: None,
            default,
            tiers: Vec::new(),
            effort_multiplier: None,
        }
    }

    pub(super) fn image_total(default: BigDecimal, mode: Option<&str>) -> Self {
        Self {
            media_mode: match mode {
                Some("per_request") => None,
                Some("video") => Some(MediaMode::Video),
                _ => Some(MediaMode::Image),
            },
            ..Self::flat(default)
        }
    }

    pub(super) fn resolve(
        rule: &ModelPricing,
        effort_multiplier: Option<BigDecimal>,
    ) -> Result<Self> {
        let default = rule
            .units
            .per_request_price
            .as_ref()
            .map(decimal)
            .transpose()?
            .unwrap_or_default();
        let mut tiers = Vec::new();
        for (min, max, units) in rule.price_intervals() {
            tiers.push(Tier {
                min,
                max,
                price: units
                    .per_request_price
                    .as_ref()
                    .map(decimal)
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
        Ok(Self {
            media_mode: match rule.billing_mode.as_str() {
                "image" => Some(MediaMode::Image),
                "video" => Some(MediaMode::Video),
                _ => None,
            },
            default,
            tiers,
            effort_multiplier,
        })
    }
    pub(super) fn mode(&self) -> &'static str {
        match self.media_mode {
            Some(MediaMode::Image) => "image",
            Some(MediaMode::Video) => "video",
            None => "per_request",
        }
    }

    fn adjusted(&self, price: &BigDecimal) -> BigDecimal {
        match &self.effort_multiplier {
            Some(k) => price * k,
            None => price.clone(),
        }
    }
    fn costs(base: BigDecimal, rate: i64) -> Result<(Amount, Amount)> {
        let charged = &base * BigDecimal::new(rate.into(), 8);
        Ok((amount(base)?, amount(charged)?))
    }
    pub(super) fn base(&self, t: TextTokens) -> BigDecimal {
        let context = i128::from(t.full_input());
        let price = self
            .tiers
            .iter()
            .find(|tier| {
                context > i128::from(tier.min) && tier.max.is_none_or(|n| context <= i128::from(n))
            })
            .map(|tier| &tier.price)
            .filter(|price| !price.is_zero())
            .unwrap_or(&self.default);
        self.adjusted(price)
    }
    pub(super) fn cost(&self, t: TextTokens, rate: i64) -> Result<(Amount, Amount)> {
        Self::costs(self.base(t), rate)
    }
    pub(super) fn reserve(&self, rate: i64) -> Result<Amount> {
        // A terminal meter can exceed the input estimate. Hold the highest
        // configured single-request price until the actual tier is known.
        let max = self
            .tiers
            .iter()
            .map(|tier| &tier.price)
            .fold(&self.default, std::cmp::max);
        Self::costs(self.adjusted(max), rate).map(|(_, actual)| actual)
    }
}
