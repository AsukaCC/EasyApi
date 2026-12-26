//! Group editor writes. Do not apply today's write rules when reading legacy prices.
use super::{Number, Pricing, UnitPrices};

impl UnitPrices {
    pub(super) fn values(&self) -> impl Iterator<Item = &Number> {
        [
            &self.input_price,
            &self.output_price,
            &self.cache_write_price,
            &self.cache_write_1h_price,
            &self.cache_write_12h_price,
            &self.cache_read_price,
            &self.per_request_price,
        ]
        .into_iter()
        .flatten()
    }
}

impl Pricing {
    pub(crate) fn has_time_pricing(&self) -> bool {
        self.time_pricing
            .as_ref()
            .and_then(|t| t.periods.as_ref())
            .is_some_and(|v| !v.is_empty())
    }

    pub(crate) fn valid_efforts(&self) -> bool {
        !self.retired_effort
            && self
                .reasoning_effort_multipliers
                .iter()
                .flatten()
                .all(|(effort, n)| {
                    matches!(
                        effort.as_str(),
                        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                    ) && n.as_f64().is_some_and(|v| v.is_finite() && v > 0.)
                })
    }

    pub(crate) fn labeled_request_price(&self, label: &str) -> Option<&Number> {
        self.intervals
            .iter()
            .flatten()
            .find(|i| i.tier_label.eq_ignore_ascii_case(label))
            .and_then(|i| i.units.per_request_price.as_ref())
    }

    // The audio billing resolver compares tier labels verbatim and skips entries
    // lacking a per-request price, including empty tiers in legacy records.
    #[cfg(feature = "legacy-postgres")]
    pub(crate) fn live_labeled_price(&self) -> Option<&Number> {
        self.intervals
            .iter()
            .flatten()
            .filter(|i| i.tier_label == "realtime")
            .find_map(|i| i.units.per_request_price.as_ref())
    }

    pub(crate) fn price_intervals(&self) -> impl Iterator<Item = (i64, Option<i64>, &UnitPrices)> {
        self.intervals
            .iter()
            .flatten()
            .filter(|i| i.units.values().next().is_some())
            .map(|i| (i.min_tokens, i.max_tokens, &i.units))
    }
}

fn normalized(model: &str) -> String {
    let name = model.trim().to_lowercase();
    if name.starts_with("claude-") {
        name.replace('.', "-")
    } else {
        name
    }
}

pub(crate) fn matched<'a>(rules: &'a [Pricing], model: &str) -> Option<&'a Pricing> {
    let model = normalized(model);
    let mut wildcard = None;
    for rule in rules {
        for pattern in rule.models.iter().flatten() {
            let pattern = normalized(pattern);
            if pattern == model {
                return Some(rule);
            }
            if wildcard.is_none()
                && pattern
                    .strip_suffix('*')
                    .is_some_and(|p| model.starts_with(p))
            {
                wildcard = Some(rule);
            }
        }
    }
    wildcard
}
