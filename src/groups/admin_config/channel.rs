// Channel and group editors share numeric fields but use different defaults and response shapes.
use super::{Pricing, TimePricing};
use crate::groups::{Error, Result};
use chrono::{NaiveTime, Timelike};
use serde_json::{Value, json};

impl Pricing {
    pub(crate) fn channel_platform(&self) -> &str {
        &self.platform
    }

    pub(crate) fn has_token_intervals(&self) -> bool {
        matches!(self.billing_mode.as_str(), "" | "token")
            && self.price_intervals().next().is_some()
    }

    pub(crate) fn time_multiplier(&self, unix_seconds: i64) -> Option<&serde_json::Number> {
        let config = self.time_pricing.as_ref()?;
        let zone = config.timezone.parse::<chrono_tz::Tz>().ok()?;
        let second = chrono::DateTime::from_timestamp(unix_seconds, 0)?
            .with_timezone(&zone)
            .num_seconds_from_midnight();
        config.periods.as_ref()?.iter().find_map(|p| {
            (wall_second(&p.start_time, false)? <= second
                && second < wall_second(&p.end_time, true)?)
            .then_some(&p.multiplier)
        })
    }

    pub(crate) fn channel_defaults(&mut self, stats: bool) {
        if !stats && self.platform.is_empty() {
            self.platform = "openai".into();
        }
        if self.billing_mode.is_empty() {
            self.billing_mode = "token".into();
        }
        if !self.has_time_pricing() {
            self.time_pricing = None;
        }
    }

    pub(crate) fn validate_channel_price(&self, stats: bool) -> Result<()> {
        if stats && self.has_time_pricing() {
            return Err(Error::Policy(
                "ACCOUNT_STATS_TIME_PRICING_UNSUPPORTED",
                "account stats pricing does not support time pricing",
            ));
        }
        self.validate_intervals()?;
        self.validate_prices()?;
        if !self.valid_efforts() {
            return Err(Error::Policy(
                "INVALID_REASONING_EFFORT_MULTIPLIER",
                "Invalid reasoning effort multiplier",
            ));
        }
        if let Some(config) = &self.time_pricing {
            if self.billing_mode != "token" {
                return Err(Error::Policy(
                    "TIME_PRICING_UNSUPPORTED_MODE",
                    "time pricing only supports token billing mode",
                ));
            }
            if !valid_time_pricing(config) {
                return Err(Error::Policy(
                    "INVALID_TIME_PRICING",
                    "Invalid time pricing periods or timezone",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn channel_card(&self, stats: bool) -> Result<Value> {
        let mut intervals: Vec<_> = self
            .intervals
            .iter()
            .flatten()
            .map(|i| {
                let mut v = json!(i.units);
                round_prices(&mut v, false, true)?;
                v["id"] = json!(uuid::Uuid::now_v7().to_string());
                v["min_tokens"] = json!(i.min_tokens);
                v["max_tokens"] = json!(i.max_tokens);
                if !i.tier_label.is_empty() {
                    v["tier_label"] = json!(i.tier_label);
                }
                v["sort_order"] = json!(i.sort_order);
                Ok(v)
            })
            .collect::<Result<_>>()?;
        intervals.sort_by(|a, b| {
            (a["sort_order"].as_i64(), a["id"].as_str())
                .cmp(&(b["sort_order"].as_i64(), b["id"].as_str()))
        });
        let mut v = json!({"id":uuid::Uuid::now_v7().to_string(),"platform":self.platform,"models":self.models.as_deref().unwrap_or_default(),"billing_mode":self.billing_mode,
            "image_input_price":self.image_input_price,"image_cache_read_price":self.image_cache_read_price,"image_output_price":self.image_output_price,
            "reasoning_effort_multipliers":self.reasoning_effort_multipliers,"intervals":intervals,"time_pricing":self.time_pricing});
        v.as_object_mut()
            .unwrap()
            .extend(json!(self.units).as_object().unwrap().clone());
        if stats {
            // These two columns only exist on the main price table.
            v["image_input_price"] = Value::Null;
            v["image_cache_read_price"] = Value::Null;
        }
        round_prices(&mut v, stats, false)?;
        Ok(v)
    }
}

// Upstream NUMERIC(20,s) columns have field-specific scales. Apply decimal
// rounding only after validating the input and before it becomes a stored price.
fn round_prices(object: &mut Value, stats: bool, interval: bool) -> Result<()> {
    for (key, value) in object.as_object_mut().expect("price object").iter_mut() {
        if !key.ends_with("_price") {
            continue;
        }
        let Some(n) = value.as_number() else {
            continue;
        };
        let scale = match (interval, stats, key.as_str()) {
            (true, _, _) => 12,
            (false, false, "image_output_price") => 8,
            (_, _, "cache_write_1h_price" | "cache_write_12h_price") => 12,
            (_, true, _) | (_, _, "per_request_price") => 10,
            _ => 12,
        };
        let units = crate::decimal::Decimal::magnitude(n)
            .and_then(|d| d.units(scale))
            .filter(|v| *v < 10i128.pow(20))
            .ok_or(Error::Data)?;
        *value = Value::Number(crate::groups::point_number(units, scale as usize));
    }
    Ok(())
}

fn wall_second(value: &str, end: bool) -> Option<u32> {
    if end && matches!(value, "00:00" | "00:00:00") {
        return Some(86400);
    }
    let layout = match value.len() {
        5 => "%H:%M",
        8 => "%H:%M:%S",
        _ => return None,
    };
    let t = NaiveTime::parse_from_str(value, layout).ok()?;
    (t.format(layout).to_string() == value && t.second() < 60)
        .then(|| t.num_seconds_from_midnight())
}

fn valid_time_pricing(config: &TimePricing) -> bool {
    if config.timezone == "Local" || config.timezone.parse::<chrono_tz::Tz>().is_err() {
        return false;
    }
    let mut bounds = Vec::new();
    for p in config.periods.iter().flatten() {
        let (Some(start), Some(end), Some(n)) = (
            wall_second(&p.start_time, false),
            wall_second(&p.end_time, true),
            p.multiplier.as_f64(),
        ) else {
            return false;
        };
        let scaled = n * 100.0;
        if p.start_time == p.end_time
            || start >= end
            || n < 0.01
            || !scaled.is_finite()
            || (scaled - scaled.round()).abs() > 1e-9
        {
            return false;
        }
        bounds.push((start, end));
    }
    bounds.sort_unstable();
    bounds.windows(2).all(|w| w[0].1 <= w[1].0)
}
