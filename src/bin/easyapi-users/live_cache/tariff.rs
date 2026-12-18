//! Compare durable usage costs to the creation-time group audio tariff.
//! A channel per-request price or a dynamic discount can produce another amount.
use bigdecimal::{BigDecimal, RoundingMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::str::FromStr;

#[derive(Serialize, Deserialize)]
pub(super) struct Tariff {
    price: Option<String>,
    rate: Option<String>,
    dynamic: Option<bool>,
}

impl Tariff {
    pub(super) fn read(snapshot: &Value) -> Self {
        // An explicit null uses the upstream realtime default. A missing field
        // does not establish which price an older snapshot actually captured.
        let number = |v: &Value| {
            v.as_number()
                .map(|n| n.as_str())
                .filter(|s| s.len() <= 128)
                .map(str::to_owned)
        };
        let price = match snapshot.get("RealtimePricePerMin") {
            Some(Value::Null) => Some("0.05".to_owned()),
            Some(v) => number(v),
            None => None,
        };
        Self {
            price,
            rate: snapshot.get("RateMultiplier").and_then(number),
            dynamic: has_dynamic_plan(&snapshot["RatePlan"]),
        }
    }
}

// buildUsageBillingCommand walks the persisted plan in order and admits only
// the selected rule with a coefficient in (0, 1). Go's omitted numeric fields are zero.
fn has_dynamic_plan(plan: &Value) -> Option<bool> {
    if plan.is_null() {
        return Some(false);
    }
    let plan = plan.as_object()?;
    let rules = match plan.get("dynamic_candidates") {
        None | Some(Value::Null) => return Some(false),
        Some(value) => value.as_array()?,
    };
    let selected = match plan.get("selected_dynamic_rule_id") {
        None | Some(Value::Null) => "",
        Some(value) => value.as_str()?,
    };
    if selected.is_empty() {
        return Some(false);
    }
    let amount = |value: Option<&Value>| match value {
        None | Some(Value::Null) => Some(BigDecimal::from(0)),
        Some(value) => bounded_decimal(value.as_number()?.as_str()),
    };
    for rule in rules {
        if rule.get("rule_id").and_then(Value::as_str) == Some(selected) {
            let coefficient = amount(rule.get("discount_coefficient"))?;
            return Some(coefficient > 0 && coefficient < 1);
        }
    }
    Some(false)
}

#[derive(Default, Serialize)]
pub(super) struct Evidence {
    unverified_billing_route: u64,
    unavailable_price_or_duration: u64,
    base_within_group_tariff: u64,
    base_outside_group_tariff: u64,
    paid_within_snapshot_tariff: u64,
    paid_outside_snapshot_tariff: u64,
    paid_with_dynamic_plan: u64,
    dynamic_amount_matches_logged_multiplier: u64,
    dynamic_amount_differs_from_logged_multiplier: u64,
    dynamic_multiplier_unverified: u64,
    paid_without_pricing_inputs: u64,
}

fn bounded_decimal(text: &str) -> Option<BigDecimal> {
    // Bound the size and exponent before aligning scales for arithmetic.
    if text.len() > 128 {
        return None;
    }
    let v = BigDecimal::from_str(text).ok()?;
    (v.fractional_digit_count().unsigned_abs() <= 128).then_some(v)
}

fn decimal(text: &str) -> Option<BigDecimal> {
    bounded_decimal(text).filter(|v| v >= &BigDecimal::from(0))
}

// The bill uses elapsed nanoseconds, while usage_logs truncates to milliseconds.
// Compare by cross multiplication so a recurring decimal (minutes) never rounds
// before we check the database's monetary precision.
fn within(ms: i64, unit: &BigDecimal, amount: &BigDecimal, scale: i64) -> bool {
    let ns = BigDecimal::from(ms) * 1_000_000;
    let ns_per_min = BigDecimal::from(60_000_000_000_i64);
    let half = BigDecimal::new(5.into(), scale + 1);
    let lower = &ns * unit;
    let upper = (ns + 999_999) * unit;
    // For nonnegative amounts, a half-unit tie rounds up.
    (amount + &half) * &ns_per_min > lower && (amount - half) * ns_per_min <= upper
}

impl Evidence {
    pub(super) fn record(
        &mut self,
        same_route: Option<bool>,
        ms: Option<i64>,
        tariff: Option<Tariff>,
        base: &str,
        paid: &str,
        logged_multiplier: Option<&str>,
    ) -> anyhow::Result<()> {
        if same_route != Some(true) {
            self.unverified_billing_route += 1;
            return Ok(());
        }
        let Some((ms, tariff, price)) = ms.filter(|ms| *ms >= 0).and_then(|ms| {
            let tariff = tariff?;
            let price = decimal(tariff.price.as_deref()?)?;
            Some((ms, tariff, price))
        }) else {
            self.unavailable_price_or_duration += 1;
            return Ok(());
        };
        let base = BigDecimal::from_str(base)?;
        let paid = BigDecimal::from_str(paid)?;
        if within(ms, &price, &base, 10) {
            self.base_within_group_tariff += 1;
        } else {
            self.base_outside_group_tariff += 1;
        }
        if tariff.dynamic == Some(true) {
            self.paid_with_dynamic_plan += 1;
            match logged_multiplier
                .and_then(decimal)
                .and_then(|rate| weighted_rate(&base, &paid, rate))
            {
                Some(true) => self.dynamic_amount_matches_logged_multiplier += 1,
                Some(false) => self.dynamic_amount_differs_from_logged_multiplier += 1,
                None => self.dynamic_multiplier_unverified += 1,
            }
        } else if tariff.dynamic == Some(false)
            && let Some(rate) = tariff.rate.as_deref().and_then(decimal)
        {
            // Normal settlement quantizes to eight decimal places. Simple-mode
            // logging can retain ten. Test each possible representation.
            let unit = price * rate;
            let fits = within(ms, &unit, &paid, 10)
                || (paid == paid.with_scale(8) && within(ms, &unit, &paid, 8));
            if fits {
                self.paid_within_snapshot_tariff += 1;
            } else {
                self.paid_outside_snapshot_tariff += 1;
            }
        } else {
            self.paid_without_pricing_inputs += 1;
        }
        Ok(())
    }
}

// The usage row preserves ten places of total cost. Atomic billing quantizes the
// original total to eight, then logs round(actual / standard, 4). Near a rounding
// boundary the row permits two standard costs. Check both without division.
fn weighted_rate(base: &BigDecimal, paid: &BigDecimal, rate: BigDecimal) -> Option<bool> {
    let half = BigDecimal::new(5.into(), 11);
    let lower = (base - &half).with_scale_round(8, RoundingMode::HalfUp);
    let upper = (base + half).with_scale_round(8, RoundingMode::HalfUp);
    if lower <= 0 || paid < &BigDecimal::from(0) {
        return None;
    }
    let half_rate = BigDecimal::new(5.into(), 5);
    Some(
        paid == &paid.with_scale(8)
            && [lower, upper].into_iter().any(|standard| {
                (&rate - &half_rate) * &standard <= *paid && (&rate + &half_rate) * standard > *paid
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn realtime_window_and_settlement_rounding() {
        let mut audit = Evidence::default();
        let mut record = |snapshot: Value, base: &str, paid: &str| {
            audit
                .record(
                    Some(true),
                    Some(60_000),
                    Some(Tariff::read(&snapshot)),
                    base,
                    paid,
                    None,
                )
                .unwrap();
        };
        record(
            json!({"RealtimePricePerMin":0.0000000049,"RateMultiplier":1}),
            "0.0000000049",
            "0",
        );
        record(
            json!({"RealtimePricePerMin":0.000000005,"RateMultiplier":1}),
            "0.000000005",
            "0",
        );
        record(
            json!({"RealtimePricePerMin":null,"RateMultiplier":0}),
            "0.05",
            "0",
        );
        record(
            json!({"RealtimePricePerMin":0,"RatePlan":{"dynamic_candidates":"invalid"}}),
            "0",
            "0",
        );
        record(json!({"RateMultiplier":1}), "0", "0");
        assert_eq!(audit.base_within_group_tariff, 4);
        assert_eq!(audit.paid_within_snapshot_tariff, 2);
        assert_eq!(audit.paid_outside_snapshot_tariff, 1);
        assert_eq!(audit.paid_without_pricing_inputs, 1);
        assert_eq!(audit.unavailable_price_or_duration, 1);
    }

    #[test]
    fn only_selected_discount_coefficients_create_a_dynamic_plan() {
        let mut plan = json!({"non_dynamic_multiplier":2,"peak_multiplier":1.5,
            "dynamic_candidates":[{"rule_id":"unused","discount_coefficient":0.25},
                {"rule_id":"selected","discount_coefficient":0.75}]});
        assert_eq!(has_dynamic_plan(&plan), Some(false));
        plan["selected_dynamic_rule_id"] = json!("unlisted");
        assert_eq!(has_dynamic_plan(&plan), Some(false));
        plan["selected_dynamic_rule_id"] = json!("selected");
        assert_eq!(has_dynamic_plan(&plan), Some(true));
        plan["dynamic_candidates"][1]["discount_coefficient"] = json!(1);
        assert_eq!(has_dynamic_plan(&plan), Some(false));
        plan["dynamic_candidates"][1]["discount_coefficient"] = json!("bad");
        assert_eq!(has_dynamic_plan(&plan), None);
    }

    #[test]
    fn weighted_rate_uses_the_billed_amount_and_the_rounded_standard_cost() {
        for (standard, paid, rate, expected) in [
            ("1.4", "1.05", "0.75", Some(true)),
            ("1.4", "1.05", "0.5", Some(false)),
            ("1", "0.75005", "0.7501", Some(true)),
            ("1", "0.75005", "0.7500", Some(false)),
            ("0.0000000150", "0.00000001", "1", Some(true)),
            ("0.0000000150", "0.00000001", "0.5", Some(true)),
            ("0", "0", "1", None),
        ] {
            assert_eq!(
                weighted_rate(
                    &decimal(standard).unwrap(),
                    &decimal(paid).unwrap(),
                    decimal(rate).unwrap()
                ),
                expected
            );
        }
    }
}
