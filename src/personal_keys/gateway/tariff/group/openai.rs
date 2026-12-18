//! Resolve Responses rates before a request leaves the gateway. Provider policy
//! applies to the merged catalog and configured units before tier selection.
use super::{Decimal, Prices, Rates, Result, ServiceTier, TokenQuote, decimal};
use crate::groups::UnitPrices;
use num_traits::Zero;
use serde_json::Number;

pub(super) fn image_output_price(
    rule: Option<&super::Rule>,
    prices: Option<&Prices>,
) -> Result<Option<Decimal>> {
    match rule {
        Some(rule) => Ok(Some(
            rule.image_output_price
                .as_ref()
                .map(decimal)
                .transpose()?
                .unwrap_or_default(),
        )),
        None => Ok(prices
            .map(|p| decimal(&p.image_output))
            .transpose()?
            .filter(|p| !p.is_zero())),
    }
}

pub(super) struct OpenAi {
    pub(super) dedicated_images: bool,
    pub(super) prices: Option<Box<Prices>>,
    pub(super) image_rates: bool,
    pub(super) anthropic_ttl: bool,
    pub(super) premium: bool,
    pub(super) scale_explicit_write: bool,
    pub(super) ultrafast: i128,
}

fn rate(configured: Option<&Number>, catalog: Option<&Number>) -> Result<Decimal> {
    configured
        .or(catalog)
        .map(decimal)
        .transpose()
        .map(Option::unwrap_or_default)
}

impl OpenAi {
    pub(super) fn quote(
        &self,
        units: &UnitPrices,
        tier: Option<ServiceTier>,
        band: bool,
        split: bool,
        long_context: bool,
        image_rule: Option<&super::Rule>,
    ) -> Result<TokenQuote> {
        let prices = self.prices.as_deref().filter(|_| !band);
        let input = rate(units.input_price.as_ref(), prices.map(|p| &p.input))?;
        let output = rate(units.output_price.as_ref(), prices.map(|p| &p.output))?;
        let read = rate(units.cache_read_price.as_ref(), prices.map(|p| &p.read))?;
        let mut short = rate(
            units.cache_write_price.as_ref(),
            prices.map(|p| &p.short_write),
        )?;
        let explicit_write =
            units.cache_write_price.is_some() || prices.is_some_and(|p| p.explicit_write);
        if self.premium && !explicit_write && short.is_zero() {
            short = &input * Decimal::new(125.into(), 2);
        }
        let long = match &units.cache_write_12h_price {
            Some(n) => decimal(n)?,
            None if self.premium && units.cache_write_price.is_none() => {
                let base = prices
                    .map(|p| decimal(&p.input))
                    .transpose()?
                    .unwrap_or_else(|| input.clone());
                base * Decimal::new(25.into(), 1)
            }
            None => short.clone(),
        };
        let five_minute = rate(
            units.cache_write_price.as_ref(),
            prices.map(|p| &p.five_minute_write),
        )?;
        let one_hour = rate(
            units
                .cache_write_1h_price
                .as_ref()
                .or(units.cache_write_price.as_ref()),
            prices.and_then(|p| p.hour_write.as_ref()),
        )?;
        let breakdown = (split || self.prices.as_ref().is_some_and(|p| p.hour_write.is_some()))
            && (!five_minute.is_zero() || !one_hour.is_zero());
        let (image_input, image_read) = if !self.image_rates {
            (Decimal::zero(), Decimal::zero())
        } else if let Some(rule) = image_rule {
            (
                rate(rule.image_input_price.as_ref(), None)?,
                rate(rule.image_cache_read_price.as_ref(), None)?,
            )
        } else {
            (
                rate(None, prices.map(|p| &p.image_input))?,
                rate(None, prices.map(|p| &p.image_read))?,
            )
        };
        let image_output = if self.dedicated_images {
            image_output_price(image_rule, prices)?
        } else {
            None
        };
        let standard = Rates {
            image_output,
            image_input,
            image_read,
            input,
            output,
            read,
            short_write: short.clone(),
            long_write: long,
            hour_write: (breakdown && self.anthropic_ttl).then_some(one_hour),
            unknown_write: if breakdown { five_minute } else { short },
        };
        let effective = match tier {
            Some(ServiceTier::Flex) => standard.scaled(&Decimal::new(5.into(), 1)),
            Some(ServiceTier::Ultrafast) => standard.scaled(&Decimal::from(self.ultrafast)),
            Some(ServiceTier::Priority) => self.priority(&standard, units, prices, breakdown)?,
            _ => standard.clone(),
        };
        Ok(TokenQuote {
            standard,
            effective,
            effort_multiplier: None,
            long_context: false,
            context: prices
                .filter(|_| long_context)
                .and_then(|p| p.context.clone()),
        })
    }

    fn priority(
        &self,
        standard: &Rates,
        units: &UnitPrices,
        prices: Option<&Prices>,
        breakdown: bool,
    ) -> Result<Rates> {
        let p = prices.map(|p| &p.priority);
        let mut input = rate(units.input_price.as_ref(), p.and_then(|p| p.input.as_ref()))?;
        let mut output = rate(
            units.output_price.as_ref(),
            p.and_then(|p| p.output.as_ref()),
        )?;
        let mut read = rate(
            units.cache_read_price.as_ref(),
            p.and_then(|p| p.read.as_ref()),
        )?;
        let mut write = rate(
            units.cache_write_price.as_ref(),
            p.and_then(|p| p.write.as_ref()),
        )?;
        if self.premium {
            if units.cache_write_price.is_none()
                && write.is_zero()
                && !prices.is_some_and(|p| p.explicit_write)
            {
                write = &input * Decimal::new(125.into(), 2);
            }
            input = &standard.input * 2;
            output = &standard.output * 2;
            if !standard.read.is_zero() {
                read = &standard.read * 2;
            }
            let explicit_write =
                units.cache_write_price.is_some() || prices.is_some_and(|p| p.explicit_write);
            if !standard.short_write.is_zero() || self.scale_explicit_write && explicit_write {
                write = &standard.short_write * 2;
            }
        }
        if [&input, &output, &read, &write]
            .into_iter()
            .all(Zero::is_zero)
        {
            return Ok(standard.scaled(&2.into()));
        }
        let active =
            |n: Decimal, fallback: &Decimal| if n.is_zero() { fallback.clone() } else { n };
        let input = active(input, &standard.input);
        let short = active(write, &standard.short_write);
        let long = if units.cache_write_12h_price.is_some() {
            standard.long_write.clone()
        } else if self.premium && units.cache_write_price.is_none() {
            if !standard.short_write.is_zero() {
                &standard.long_write * &short / &standard.short_write
            } else if !standard.input.is_zero() {
                &standard.long_write * &input / &standard.input
            } else {
                &standard.long_write * 2
            }
        } else {
            short.clone()
        };
        Ok(Rates {
            image_output: standard.image_output.clone(),
            image_input: standard.image_input.clone(),
            image_read: standard.image_read.clone(),
            input,
            output: active(output, &standard.output),
            read: active(read, &standard.read),
            hour_write: standard.hour_write.clone(),
            unknown_write: if breakdown {
                standard.unknown_write.clone()
            } else {
                short.clone()
            },
            short_write: short,
            long_write: long,
        })
    }
}
