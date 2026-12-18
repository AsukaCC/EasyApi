use super::super::{
    Error, GroupTextQuote, Result, TextTokens,
    tariff::group::{amount, decimal},
    tariff::{account_stats::StatsQuote, group::TextModel},
};
use crate::{groups::ModelPricing, image_request::output::Tier, wallet::Amount};
use bigdecimal::BigDecimal;
use num_traits::Zero;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) struct Schedule {
    tiers: [Unit; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<GroupTextQuote>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    only_without_images: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    empty_request: Option<Unit>,
}
#[derive(Serialize, Deserialize)]
struct Unit {
    default: BigDecimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    billing_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    context: Vec<(i64, Option<i64>, BigDecimal)>,
}
impl Unit {
    fn fixed(default: BigDecimal) -> Self {
        Self {
            default,
            billing_mode: None,
            context: Vec::new(),
        }
    }
    fn total(&self, count: u64, input: i64) -> BigDecimal {
        let price = self
            .context
            .iter()
            .find(|(min, max, _)| input > *min && max.is_none_or(|m| input <= m))
            .map(|t| &t.2)
            .filter(|p| !p.is_zero())
            .unwrap_or(&self.default);
        price * BigDecimal::from(count)
    }
    fn rule(rule: &ModelPricing, label: &str) -> Result<Self> {
        let mode = Some(rule.billing_mode.clone());
        if !label.is_empty()
            && let Some(price) = rule
                .labeled_request_price(label)
                .map(decimal)
                .transpose()?
                .filter(|p| !p.is_zero())
        {
            return Ok(Self {
                billing_mode: mode,
                ..Self::fixed(price)
            });
        }
        let mut context = Vec::new();
        for (min, max, unit) in rule.price_intervals() {
            context.push((
                min,
                max,
                unit.per_request_price
                    .as_ref()
                    .map(decimal)
                    .transpose()?
                    .unwrap_or_default(),
            ));
        }
        Ok(Self {
            billing_mode: mode,
            default: rule
                .units
                .per_request_price
                .as_ref()
                .map(decimal)
                .transpose()?
                .unwrap_or_default(),
            context,
        })
    }
}

fn tier_unit(
    target: TextModel<'_>,
    config: &Value,
    group: Option<&ModelPricing>,
    channel: Option<&ModelPricing>,
    tier: Tier,
) -> Result<Unit> {
    let (label, field, tenths): (&str, &str, i64) = match tier {
        Tier::One => ("1K", "image_price_1k", 10),
        Tier::Two => ("2K", "image_price_2k", 15),
        Tier::Four => ("4K", "image_price_4k", 20),
    };
    let model = target.name;
    let catalog = target.catalog;
    let rule = group.or(channel);
    let per_image = rule.filter(|r| {
        matches!(r.billing_mode.as_str(), "image" | "per_request")
            || (target.tariff == super::super::Tariff::GeminiNative
                && group.is_none()
                && r.billing_mode == "video")
    });
    if group.is_some()
        && let Some(r) = per_image
    {
        return Unit::rule(r, label);
    }
    if let Some(n) = config[field].as_number() {
        return Ok(Unit::fixed(decimal(n)?));
    }
    if let Some(r) = per_image {
        return Unit::rule(r, label);
    }
    let base = catalog
        .image_unit_price(model)
        .as_ref()
        .map(decimal)
        .transpose()?
        .filter(|v| !v.is_zero())
        .unwrap_or_else(|| BigDecimal::new(134.into(), 3));
    let grok = match model.trim().to_ascii_lowercase().as_str() {
        "grok-imagine-image-2.0" => Some(if label == "1K" { 6 } else { 8 }),
        "grok-imagine-image-quality" => Some(if label == "1K" { 5 } else { 7 }),
        "grok-imagine" | "grok-imagine-image" | "grok-imagine-edit" => Some(2),
        _ => None,
    };
    Ok(Unit::fixed(grok.map_or_else(
        || &base * BigDecimal::new(tenths.into(), 1),
        |v: i64| BigDecimal::new(v.into(), 2),
    )))
}

/// Only the request's selected size and its applicable price are frozen.
#[derive(Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) struct GeminiImagePrice {
    size: Option<Tier>,
    input_size: Option<String>,
    model_fallback: bool,
    unit: Option<Unit>,
    effort: Option<BigDecimal>,
}
impl GeminiImagePrice {
    pub(in crate::personal_keys::gateway) fn resolve(
        target: TextModel<'_>,
        config: &Value,
        group: Option<&ModelPricing>,
        channel: Option<&ModelPricing>,
        input: Option<&str>,
        model_fallback: bool,
        effort: Option<&str>,
    ) -> Result<Self> {
        let input = input.map(str::trim);
        let size = input.and_then(Tier::classify);
        let input_size = input
            .filter(|s| s.len() <= 32 && (size.is_some() || s.eq_ignore_ascii_case("auto")))
            .map(str::to_owned);
        let rule = group.or(channel);
        let unit = if rule.is_some_and(|r| matches!(r.billing_mode.as_str(), "" | "token")) {
            None
        } else {
            Some(tier_unit(
                target,
                config,
                group,
                channel,
                size.unwrap_or(Tier::Two),
            )?)
        };
        let effort = if unit.as_ref().is_some_and(|u| u.billing_mode.is_some()) {
            rule.and_then(|r| r.reasoning_effort_multipliers.as_ref()?.get(effort?))
                .map(decimal)
                .transpose()?
        } else {
            None
        };
        Ok(Self {
            size,
            input_size,
            unit,
            model_fallback,
            effort,
        })
    }
    pub(in crate::personal_keys::gateway) fn count(&self, observed: u64) -> u64 {
        observed.max(u64::from(self.model_fallback))
    }
    pub(in crate::personal_keys::gateway) fn quote(
        &self,
        count: u64,
        input: i64,
    ) -> Option<GroupTextQuote> {
        let unit = self.unit.as_ref().filter(|_| count > 0)?;
        let mut total = unit.total(count, input);
        if let Some(k) = &self.effort {
            total *= k;
        }
        Some(GroupTextQuote::gemini_images(
            total,
            unit.billing_mode.as_deref(),
        ))
    }
}

#[derive(Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) struct ResponsesImagePrice {
    pub model: String,
    pub size: String,
    pub quote: Quote,
}

impl ResponsesImagePrice {
    pub(in crate::personal_keys::gateway) fn estimate(
        &self,
        rate: i64,
        input: u64,
        max: u64,
    ) -> Result<Amount> {
        if let Some(token) = &self.quote.customer.token {
            return token.estimate(input, max, rate, false, true);
        }
        self.quote
            .estimate(Tier::classify(&self.size).unwrap_or(Tier::Two), 1, rate)
    }
}

pub(in crate::personal_keys::gateway) enum ImagePricing<'a> {
    Endpoint,
    Responses {
        tier: Option<super::super::ServiceTier>,
        effort: Option<&'a str>,
    },
}

impl Schedule {
    pub(in crate::personal_keys::gateway) fn resolve(
        target: TextModel<'_>,
        at: i64,
        config: &Value,
        group: Option<&ModelPricing>,
        channel: Option<&ModelPricing>,
        pricing: ImagePricing<'_>,
    ) -> Result<Self> {
        let (forced, tier, effort) = match pricing {
            ImagePricing::Endpoint => (config["image_count_billing"] == true, None, None),
            ImagePricing::Responses { tier, effort } => (false, tier, effort),
        };
        let model = target.name;
        let catalog = target.catalog;
        let rule = group.or(channel);
        let token_rule = rule.filter(|r| matches!(r.billing_mode.as_str(), "" | "token"));
        let token = if forced {
            None
        } else if let Some(r) = token_rule {
            Some(if group.is_some() {
                r.group_price(target, tier, effort)?
            } else {
                r.channel_price(
                    target,
                    tier,
                    effort,
                    at,
                    config["long_context_pricing_enabled"] != false,
                )?
            })
        } else if matches!(pricing, ImagePricing::Endpoint)
            && rule.is_none()
            && catalog.lookup_at(model, Some(at)).is_some()
        {
            Some(target.catalog_quote(None, at, None)?)
        } else {
            None
        };
        let mut tiers = [
            tier_unit(target, config, group, channel, Tier::One)?,
            tier_unit(target, config, group, channel, Tier::Two)?,
            tier_unit(target, config, group, channel, Tier::Four)?,
        ];
        if let Some(multiplier) =
            rule.and_then(|r| r.reasoning_effort_multipliers.as_ref()?.get(effort?))
        {
            let factor = decimal(multiplier)?;
            for unit in tiers.iter_mut().filter(|u| u.billing_mode.is_some()) {
                unit.default *= &factor;
                for (_, _, price) in &mut unit.context {
                    *price *= &factor;
                }
            }
        }
        Ok(Self {
            token,
            only_without_images: !forced && rule.is_none(),
            empty_request: rule
                .filter(|r| matches!(r.billing_mode.as_str(), "per_request" | "image" | "video"))
                .map(|r| Unit::rule(r, ""))
                .transpose()?,
            tiers,
        })
    }
    fn unit(&self, tier: Tier, count: u64) -> &Unit {
        if count == 0
            && let Some(empty) = &self.empty_request
        {
            return empty;
        }
        &self.tiers[match tier {
            Tier::One => 0,
            Tier::Two => 1,
            Tier::Four => 2,
        }]
    }
    fn total(&self, tier: Tier, count: u64, input: i64) -> BigDecimal {
        let unit = self.unit(tier, count);
        let count = if unit.billing_mode.is_some() {
            count.max(1)
        } else {
            count
        };
        unit.total(count, input)
    }
}
#[derive(Serialize, Deserialize)]
pub(in crate::personal_keys::gateway) struct Quote {
    pub(in crate::personal_keys::gateway) customer: Schedule,
    // Up to 0316, account statistics used the frozen per-image schedule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::personal_keys::gateway) account: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::personal_keys::gateway) custom_stats: Option<StatsQuote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::personal_keys::gateway) catalog_stats: Option<GroupTextQuote>,
}

pub(in crate::personal_keys::gateway) struct Costs {
    pub base: BigDecimal,
    pub actual: Amount,
    pub account: Option<BigDecimal>,
    pub mode: Option<String>,
    pub details: Option<crate::image_request::output::TokenCosts>,
}

impl Quote {
    pub(super) fn estimate(&self, tier: Tier, count: u64, rate: i64) -> Result<Amount> {
        amount(self.customer.total(tier, count, 0) * BigDecimal::new(rate.into(), 8))
    }

    pub(in crate::personal_keys::gateway) fn costs(
        &self,
        meter: &crate::image_request::output::MeteredImage,
        tokens: TextTokens,
        generated: u32,
        rate: i64,
    ) -> Result<Costs> {
        let output = &meter.output;
        let count_price =
            |s: &Schedule| s.total(output.tier, output.count, meter.reported_input.into());
        let token = self
            .customer
            .token
            .as_ref()
            .filter(|_| !self.customer.only_without_images || output.count == 0);
        let (base, details) = if let Some(q) = token {
            let (parts, increased) = q.image_parts(tokens, generated)?;
            let base = parts.iter().sum();
            let [i, o, r, w, ii, io] = parts;
            let number = |n: BigDecimal| {
                n.normalized()
                    .to_string()
                    .parse()
                    .map_err(|_| Error::storage())
            };
            let detail = crate::image_request::output::TokenCosts {
                input: number(i)?,
                output: number(o)?,
                read: number(r)?,
                write: number(w)?,
                image_input: number(ii)?,
                image_output: number(io)?,
                long_context: increased && rate > 0,
            };
            (base, Some(detail))
        } else {
            (count_price(&self.customer), None)
        };
        let account = match self
            .custom_stats
            .as_ref()
            .and_then(|q| q.media_cost(tokens, None, output.count, generated))
        {
            Some(custom) => Some(custom),
            None => match &self.catalog_stats {
                Some(q) => {
                    let total: BigDecimal = q.image_parts(tokens, generated)?.0.into_iter().sum();
                    (!total.is_zero()).then_some(total)
                }
                None => self.account.as_ref().map(count_price),
            },
        };
        let mode = if token.is_some() || self.customer.only_without_images && output.count == 0 {
            Some("token".to_owned())
        } else {
            self.customer
                .unit(output.tier, output.count)
                .billing_mode
                .clone()
        };
        let actual = amount(&base * BigDecimal::new(rate.into(), 8))?;
        Ok(Costs {
            base,
            actual,
            account,
            details,
            mode,
        })
    }
}
