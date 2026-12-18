//! Group editor writes. Do not apply today's write rules when reading legacy prices.
use super::{Error, Number, Pricing, Result, UnitPrices};
use serde_json::Value;

const INTERVALS: Error = Error::Policy("INVALID_PRICING_INTERVALS", "Invalid pricing intervals");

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

// Retain the original decimal in storage and the response. Binary64 is only a
// wire range check (the fixed Go DTO uses float64); never round money through it.
fn nonnegative(n: &Number) -> bool {
    n.as_f64().is_some_and(|v| v.is_finite() && v >= 0.)
        && (!n.as_str().starts_with('-')
            || !n
                .as_str()
                .split(['E', 'e'])
                .next()
                .unwrap()
                .bytes()
                .any(|b| matches!(b, b'1'..=b'9')))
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

    fn by_tier(&self) -> bool {
        matches!(
            self.billing_mode.as_str(),
            "per_request" | "image" | "video"
        )
    }

    pub(super) fn validate_intervals(&self) -> Result<()> {
        let Some(intervals) = &self.intervals else {
            return Ok(());
        };
        for i in intervals {
            if i.min_tokens < 0
                || i.max_tokens.is_some_and(|max| max <= i.min_tokens)
                || !i.units.values().all(nonnegative)
            {
                return Err(INTERVALS);
            }
        }
        if !self.by_tier() {
            // Validate a sorted view; the editor must get its original order back.
            let mut bounds: Vec<_> = intervals
                .iter()
                .map(|i| (i.min_tokens, i.max_tokens))
                .collect();
            bounds.sort_unstable();
            if bounds
                .windows(2)
                .any(|w| w[0].1.is_none_or(|hi| hi > w[1].0))
            {
                return Err(INTERVALS);
            }
        }
        Ok(())
    }

    pub(super) fn validate_prices(&self) -> Result<()> {
        let intervals = self.intervals.as_deref().unwrap_or_default();
        if self.by_tier() && intervals.is_empty() && self.units.per_request_price.is_none() {
            return Err(Error::Policy(
                "BILLING_MODE_MISSING_PRICE",
                "Set a per-request price or a pricing tier",
            ));
        }
        if !self
            .units
            .values()
            .chain(
                [
                    &self.image_input_price,
                    &self.image_cache_read_price,
                    &self.image_output_price,
                ]
                .into_iter()
                .flatten(),
            )
            .all(nonnegative)
        {
            return Err(Error::Policy(
                "NEGATIVE_PRICE",
                "Prices must be finite and nonnegative",
            ));
        }
        if intervals.iter().any(|i| i.units.values().next().is_none()) {
            return Err(Error::Policy(
                "INTERVAL_MISSING_PRICE",
                "Each interval needs at least one price",
            ));
        }
        Ok(())
    }
}

pub(in crate::groups) fn normalize(raw: Value, platform: &str) -> Result<Value> {
    let mut entries: Vec<Pricing> =
        serde_json::from_value(raw).map_err(|_| Error::BadUpdate("Invalid model pricing"))?;
    // ChannelModelPricing.UnmarshalJSON runs during binding, before any group rules.
    for p in &entries {
        if p.retired_effort {
            return Err(Error::BadUpdate(
                "Invalid request: max_reasoning_effort_multiplier is no longer supported; use reasoning_effort_multipliers",
            ));
        }
        if !p.valid_efforts() {
            return Err(Error::BadUpdate(
                "Invalid request: reasoning_effort_multipliers must contain supported levels with positive finite values",
            ));
        }
    }
    let mut patterns = Vec::new();
    for p in &mut entries {
        p.id.clear();
        p.channel_id.clear();
        if p.time_pricing
            .take()
            .is_some_and(|t| t.periods.is_some_and(|v| !v.is_empty()))
        {
            return Err(Error::Policy(
                "GROUP_MODEL_TIME_PRICING_UNSUPPORTED",
                "Group model pricing does not support time pricing",
            ));
        }
        if p.platform.trim().is_empty() {
            p.platform = platform.to_owned();
        }
        let models = p
            .models
            .as_mut()
            .filter(|m| !m.is_empty())
            .ok_or(Error::Policy(
                "GROUP_MODEL_PRICING_MODELS_REQUIRED",
                "Each pricing entry requires at least one model",
            ))?;
        for model in models {
            *model = model.trim().to_owned();
            let prefix = model.strip_suffix('*');
            let mut key = prefix.unwrap_or(model).trim().to_lowercase();
            if key.starts_with("claude-") {
                key = key.replace('.', "-");
            }
            patterns.push((p.platform.as_str(), key, prefix.is_some()));
        }
    }
    // In lexical order a wildcard's first possible descendant is its neighbour.
    patterns.sort_unstable();
    if patterns
        .windows(2)
        .any(|w| w[0].0 == w[1].0 && (w[0].1 == w[1].1 || (w[0].2 && w[1].1.starts_with(&w[0].1))))
    {
        return Err(Error::Policy(
            "MODEL_PATTERN_CONFLICT",
            "Model patterns overlap within a platform",
        ));
    }
    for p in &entries {
        p.validate_intervals()?;
    }
    for p in &entries {
        p.validate_prices()?;
    }
    Ok(serde_json::to_value(entries)?)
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
