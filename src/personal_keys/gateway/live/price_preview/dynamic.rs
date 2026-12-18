//! Project each expired call against the same candidate database snapshot.
//! This reads personal quota and spendable points without consuming either.
use super::{BillingRoute, number};
use crate::{personal_keys::gateway::settlement::dynamic::allocate, wallet::Amount};
use anyhow::{Context, Result};
use bigdecimal::{BigDecimal, RoundingMode};
use num_traits::ToPrimitive;
use serde::Serialize;
use serde_json::Value;
use sqlx::SqliteConnection;

#[derive(Default, Serialize)]
pub(super) struct Summary {
    fixed_quotes: u64,
    dynamic_quotes: u64,
    missing_inputs: u64,
    amount: Amount,
    personal_quota_usage: Amount,
}

pub(super) enum Price {
    Fixed(Amount),
    Dynamic { cost: Amount, quota: Amount },
}

impl Price {
    pub(super) fn cost(&self) -> Amount {
        match self {
            Self::Fixed(cost) | Self::Dynamic { cost, .. } => *cost,
        }
    }
}

impl Summary {
    pub(super) fn record(&mut self, price: Option<Price>) -> Result<()> {
        let cost = match price {
            Some(Price::Fixed(cost)) => {
                self.fixed_quotes += 1;
                cost
            }
            Some(Price::Dynamic { cost, quota }) => {
                self.dynamic_quotes += 1;
                self.personal_quota_usage
                    .add(quota)
                    .context("Live quota projection out of range")?;
                cost
            }
            None => {
                self.missing_inputs += 1;
                return Ok(());
            }
        };
        self.amount
            .add(cost)
            .context("Live adjusted price out of range")?;
        Ok(())
    }
}

struct Rule<'a> {
    group: uuid::Uuid,
    id: &'a str,
    window: &'a str,
    fallback_e8: i64,
    dynamic_base_e8: i64,
    coefficient_e4: i128,
    quota: Option<i128>,
}

enum Plan<'a> {
    Fixed,
    Dynamic(Rule<'a>),
}

fn numeric(field: &Value) -> Option<BigDecimal> {
    if field.is_null() {
        Some(0.into())
    } else {
        number(field.as_number()?)
    }
}

fn units(value: BigDecimal, scale: i64) -> Option<i128> {
    value
        .with_scale_round(scale, RoundingMode::HalfUp)
        .into_bigint_and_scale()
        .0
        .to_i128()
}

fn plan(value: &Value) -> Option<Plan<'_>> {
    if value.is_null() {
        return Some(Plan::Fixed);
    }
    let fields = value.as_object()?;
    let rules = match fields.get("dynamic_candidates") {
        None | Some(Value::Null) => return Some(Plan::Fixed),
        Some(v) => v.as_array()?,
    };
    let id = match fields.get("selected_dynamic_rule_id") {
        None | Some(Value::Null) => "",
        Some(v) => v.as_str()?,
    };
    if id.is_empty() || rules.is_empty() {
        return Some(Plan::Fixed);
    }
    let base = numeric(&value["non_dynamic_multiplier"])?;
    let peak = numeric(&value["peak_multiplier"])?;
    let fallback = if base < 0 {
        numeric(&value["base_multiplier"])?
    } else {
        base.clone()
    } * &peak;
    for rule in rules {
        if rule["rule_id"].as_str() != Some(id) {
            continue;
        }
        let coefficient = numeric(&rule["discount_coefficient"])?;
        if coefficient <= 0 || coefficient >= 1 {
            continue;
        }
        let dynamic_base =
            if rule["apply_user_multiplier"] != true && !value["group_rule_multiplier"].is_null() {
                numeric(&value["group_rule_multiplier"])? * &peak
            } else {
                fallback.clone()
            };
        if dynamic_base < 0 {
            return None;
        }
        let group = value["group_id"].as_str()?.parse().ok()?;
        let key = rule["quota_key"].as_str().unwrap_or("");
        let personal = numeric(&rule["personal_quota_amount"])?;
        let shared = numeric(&rule["shared_quota_amount"])?;
        if fallback < 0 || personal < 0 || shared < 0 {
            return None;
        }
        return Some(Plan::Dynamic(Rule {
            group,
            id,
            window: key,
            dynamic_base_e8: units(dynamic_base, 8)?.try_into().ok()?,
            fallback_e8: units(fallback, 8)?.try_into().ok()?,
            coefficient_e4: units(coefficient, 4)?,
            quota: if personal > 0 {
                Some(units(personal, 8)?)
            } else if shared > 0 {
                Some(units(shared, 8)?)
            } else {
                None
            },
        }));
    }
    Some(Plan::Fixed)
}

pub(super) struct Inputs<'a> {
    pub plan: &'a Value,
    pub owner: &'a str,
    pub standard: Amount,
    pub initial: Amount,
    pub account: Option<Amount>,
    pub wallet_charge: bool,
    pub route: &'a BillingRoute,
}

pub(super) async fn project(db: &mut SqliteConnection, input: Inputs<'_>) -> Result<Option<Price>> {
    if input.standard.units() == 0 {
        return Ok(Some(Price::Fixed(input.initial)));
    }
    let rule = match plan(input.plan) {
        Some(Plan::Fixed) => return Ok(Some(Price::Fixed(input.initial))),
        Some(Plan::Dynamic(rule)) => rule,
        None => return Ok(None),
    };
    let Some(account) = input.account else {
        return Ok(None);
    };
    let funds = match input.route {
        BillingRoute::Wallet if input.wallet_charge => {
            let wallet: Option<(String, String)> = sqlx::query_as(
                "SELECT recharge_balance,bonus_balance FROM wallet_balances WHERE user_id=?",
            )
            .bind(input.owner)
            .fetch_optional(&mut *db)
            .await?;
            let Some((recharge, bonus)) = wallet.and_then(|(r, b)| {
                Some((
                    Amount::from_decimal_text(&r)?,
                    Amount::from_decimal_text(&b)?,
                ))
            }) else {
                return Ok(None);
            };
            (recharge.units() + bonus.units()).max(0)
        }
        BillingRoute::Wallet | BillingRoute::Subscription | BillingRoute::SubscriptionInactive => 0,
        _ => return Ok(None),
    };
    // The repository always applies the plan's fallback multiplier to any
    // uncovered standard cost, even when a subscription cannot use wallet funds.
    if funds == 0 || rule.dynamic_base_e8 == 0 || !(1..10_000).contains(&rule.coefficient_e4) {
        let cost = units(
            BigDecimal::new(input.standard.units().into(), 8)
                * BigDecimal::new(rule.fallback_e8.into(), 8),
            8,
        )
        .and_then(Amount::from_units);
        return Ok(cost.map(|cost| Price::Dynamic {
            cost,
            quota: Amount::default(),
        }));
    }
    let Ok(rule_id) = rule.id.parse::<uuid::Uuid>() else {
        return Ok(None);
    };
    if rule.window.trim().is_empty() {
        return Ok(None);
    }
    // A missing personal counter starts at zero only if the referenced group
    // exists. Creating a counter otherwise would fail its foreign key at posting.
    let used: Option<String> = sqlx::query_scalar(
        "SELECT coalesce(r.used_amount,'0') FROM groups g LEFT JOIN user_dynamic_rate_usage r
         ON r.group_id=g.id AND r.user_id=? AND r.rule_id=? AND r.window_start=? WHERE g.id=?",
    )
    .bind(input.owner)
    .bind(rule_id.to_string())
    .bind(rule.window)
    .bind(rule.group.to_string())
    .fetch_optional(db)
    .await?;
    let Some(used) = used
        .as_deref()
        .and_then(Amount::from_decimal_text)
        .filter(|n| n.units() >= 0)
    else {
        return Ok(None);
    };
    let allowance = rule.quota.map(|cap| (cap - used.units()).max(0));
    let Ok(result) = allocate(
        input.standard.units(),
        account.units(),
        rule.fallback_e8,
        rule.dynamic_base_e8,
        rule.coefficient_e4,
        funds,
        allowance,
    ) else {
        return Ok(None);
    };
    if Amount::from_units(used.units() + result.account_units).is_none() {
        return Ok(None);
    }
    Ok(
        Amount::from_units(result.account_units).map(|quota| Price::Dynamic {
            cost: result.cost,
            quota,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn positive_personal_cap_survives_rounding_in_imported_calls() {
        for (personal, shared, expected) in [
            (json!(0.000000001), json!(5), Some(0)),
            (json!(0), json!(0.000000005), Some(1)),
            (json!(0), json!(0), None),
        ] {
            let input = json!({
                "group_id":"00000000-0000-7000-8000-000000000001",
                "non_dynamic_multiplier":1,"peak_multiplier":1,"selected_dynamic_rule_id":"sale",
                "dynamic_candidates":[{"rule_id":"sale","quota_key":"window","discount_coefficient":0.5,
                    "personal_quota_amount":personal,"shared_quota_amount":shared}]
            });
            let Some(Plan::Dynamic(rule)) = plan(&input) else {
                panic!("missing dynamic plan")
            };
            assert_eq!(rule.quota, expected);
        }
    }
}
