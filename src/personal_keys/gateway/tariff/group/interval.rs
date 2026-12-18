//! Channel Token cards choose a rate for the entire request from total input.
//! Interval fields start at zero. A gap inherits the catalog rather than the
//! flat fields on the interval's parent.
use super::{Result, Rule, ServiceTier, TextModel, TextTokens, TokenQuote, decimal, unsupported};
use crate::{groups::UnitPrices, wallet::Amount};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct Band {
    min: u64,
    max: Option<u64>,
    quote: TokenQuote,
}

// Keep the original flat snapshot shape readable. A ladder has a distinct
// shape so old binaries cannot accidentally settle it at the fallback rate.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum TokenSchedule {
    Flat(TokenQuote),
    Intervals {
        token_intervals: Vec<Band>,
        fallback: TokenQuote,
    },
}

impl TokenSchedule {
    pub(super) fn intervals(
        rule: &Rule,
        model: TextModel<'_>,
        tier: Option<ServiceTier>,
        effort: Option<&str>,
        at: i64,
        enabled: bool,
    ) -> Result<Self> {
        if !rule.valid_efforts() {
            return Err(unsupported());
        }
        let basis = model.basis(None)?;
        // Upstream builds matched interval rates from the band alone. The parent
        // effort map is used only by the base pricing selected in a gap.
        let band_effort = super::default_token_effort(model.name, effort);
        let time = rule.time_multiplier(at).map(decimal).transpose()?;
        let split = rule.units.cache_write_1h_price.is_some()
            || rule
                .price_intervals()
                .any(|(_, _, u)| u.cache_write_1h_price.is_some());
        let mut bands = Vec::new();
        for (min, max, units) in rule.price_intervals() {
            let mut quote = basis.rates(units, tier, true, split, false, Some(rule))?;
            quote.apply_effort(band_effort.clone());
            if let Some(k) = &time {
                quote.scale(k);
            }
            bands.push(Band {
                min: min.try_into().map_err(|_| unsupported())?,
                max: max
                    .map(u64::try_from)
                    .transpose()
                    .map_err(|_| unsupported())?,
                quote,
            });
        }
        bands.sort_by_key(|band| band.min);
        if !enabled {
            return bands
                .into_iter()
                .next()
                .map(|b| Self::Flat(b.quote))
                .ok_or_else(unsupported);
        }
        let effort = rule.token_effort(model.name, effort)?;
        let mut fallback = basis.rates(
            &UnitPrices::default(),
            tier,
            false,
            false,
            false,
            Some(rule),
        )?;
        for factor in [time, effort].iter().flatten() {
            fallback.scale(factor);
        }
        Ok(Self::Intervals {
            token_intervals: bands,
            fallback,
        })
    }

    pub(super) fn at(&self, t: TextTokens) -> &TokenQuote {
        match self {
            Self::Flat(q) => q,
            Self::Intervals {
                token_intervals,
                fallback,
            } => {
                let n = t.full_input();
                let end = token_intervals.partition_point(|b| b.min < n);
                token_intervals[..end]
                    .last()
                    .filter(|b| b.max.is_none_or(|hi| n <= hi))
                    .map_or(fallback, |b| &b.quote)
            }
        }
    }
    pub(super) fn reserve(
        &self,
        i: u64,
        o: u64,
        rate: i64,
        free: bool,
        images: bool,
    ) -> Result<Amount> {
        let (token_intervals, fallback) = match self {
            Self::Flat(flat) => return flat.reserve(i, o, rate, free, images),
            Self::Intervals {
                token_intervals,
                fallback,
            } => (token_intervals, fallback),
        };
        // A lower actual input can land in a more expensive band. Check the
        // largest reachable input in every band and in the gaps.
        let mut gap = i;
        let mut hold = Amount::default();
        for b in token_intervals.iter().rev() {
            let hi = i.min(b.max.unwrap_or(i));
            if hi > b.min {
                hold = hold.max(b.quote.reserve(hi, o, rate, free, images)?);
                if gap > b.min && gap <= hi {
                    gap = b.min;
                }
            }
        }
        Ok(hold.max(fallback.reserve(gap, o, rate, free, images)?))
    }
}
