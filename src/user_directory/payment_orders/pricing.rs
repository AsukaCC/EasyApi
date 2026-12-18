use crate::{
    decimal::Decimal,
    groups::point_number,
    wallet::{Amount, recharge_tiers},
};
use num_bigint_dig::BigUint;
use serde::Serialize;
use serde_json::{Number, Value, json};

#[derive(Debug)]
pub(super) enum PricingError {
    Amount,
    Configuration,
}

#[derive(Serialize)]
pub(super) struct RechargePrice {
    pub(super) principal_amount: Number,
    base_points: Number,
    bonus_points: Number,
    credited_points: Number,
    fee_amount: Number,
    pub(super) pay_amount: Number,
    #[serde(skip_serializing_if = "Option::is_none")]
    bonus_tier_snapshot: Option<Value>,
}

fn fee_cents(principal: i128, rate: &Number) -> Option<i128> {
    let rate_decimal = Decimal::magnitude(rate)?;
    if rate.as_str().starts_with('-') || rate_decimal.digits.is_empty() {
        return Some(0);
    }
    // The upstream decimal division rounds to 16 places in CNY before rounding the fee up to cents.
    let coefficient = rate_decimal.digits.parse::<BigUint>().ok()?;
    let product = (coefficient * BigUint::from(principal as u128)).to_string();
    let point = product.len() as i64 + rate_decimal.point - rate_decimal.digits.len() as i64 - 4;
    let fee = Decimal {
        digits: product,
        point,
    }
    .units(16)?;
    const CENT: i128 = 100_000_000_000_000;
    Some(fee / CENT + i128::from(fee % CENT != 0))
}

pub(super) fn price(amount: &Number, cfg: &Value) -> Result<RechargePrice, PricingError> {
    let d = Decimal::magnitude(amount).ok_or(PricingError::Amount)?;
    if amount.as_str().starts_with('-')
        || d.digits.is_empty()
        || d.digits.len() as i64 - d.point > 2
    {
        return Err(PricingError::Amount);
    }
    let principal = d.units(2).ok_or(PricingError::Amount)?;
    let base = principal
        .checked_mul(1_000_000)
        .and_then(Amount::from_units)
        .ok_or(PricingError::Amount)?;
    let tiers = recharge_tiers(&cfg["recharge_bonus_tiers"].to_string())
        .map_err(|_| PricingError::Configuration)?;
    let tier = tiers.range(..=principal).next_back();
    let percent = tier.map_or(0, |(_, pct)| *pct);
    // Principal cents times hundredths of a percent gives millionths of a point.
    let bonus = principal * percent * 100;
    let credited = Amount::from_units(base.units() + bonus).ok_or(PricingError::Amount)?;
    let rate = cfg["recharge_fee_rate"]
        .as_number()
        .ok_or(PricingError::Configuration)?;
    let fee = fee_cents(principal, rate).ok_or(PricingError::Configuration)?;
    let pay = principal
        .checked_add(fee)
        .filter(|v| *v <= i128::from(i64::MAX))
        .ok_or(PricingError::Amount)?;
    let principal_amount = point_number(principal, 2);
    let bonus_points = point_number(bonus, 8);
    let bonus_tier_snapshot=tier.filter(|_|bonus>0).map(|(threshold,pct)|json!({"threshold_cny":point_number(*threshold,2),"bonus_percent":point_number(*pct,2),"bonus_points":bonus_points}));
    Ok(RechargePrice {
        base_points: principal_amount.clone(),
        principal_amount,
        bonus_points,
        credited_points: point_number(credited.units(), 8),
        fee_amount: point_number(fee, 2),
        pay_amount: point_number(pay, 2),
        bonus_tier_snapshot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quote_separates_fees_points_and_the_highest_eligible_tier() {
        let cfg = json!({"recharge_fee_rate":2.51,"recharge_bonus_tiers":[
            {"threshold_cny":50,"bonus_percent":5},{"threshold_cny":100,"bonus_percent":12.34},{"threshold_cny":200,"bonus_percent":0}
        ]});
        let quote = price(&"199.99".parse().unwrap(), &cfg).unwrap();
        assert_eq!(quote.principal_amount.to_string(), "199.99");
        assert_eq!(quote.fee_amount.to_string(), "5.02");
        assert_eq!(quote.pay_amount.to_string(), "205.01");
        assert_eq!(quote.base_points.to_string(), "199.99");
        assert_eq!(quote.bonus_points.to_string(), "24.678766");
        assert_eq!(quote.credited_points.to_string(), "224.668766");
        assert_eq!(
            quote.bonus_tier_snapshot.unwrap(),
            json!({"threshold_cny":100,"bonus_percent":12.34,"bonus_points":24.678766})
        );
        let no_bonus = price(&200.into(), &cfg).unwrap();
        assert!(no_bonus.bonus_tier_snapshot.is_none());
        assert_eq!(no_bonus.credited_points.to_string(), "200");
        assert_eq!(no_bonus.fee_amount.to_string(), "5.02");
    }

    #[test]
    fn tiny_fee_and_wallet_storage_boundaries() {
        let cfg = json!({"recharge_fee_rate":0.01,"recharge_bonus_tiers":null});
        let q = price(&"1e-2".parse().unwrap(), &cfg).unwrap();
        assert_eq!(q.pay_amount.to_string(), "0.02");
        assert_eq!(q.credited_points.to_string(), "0.01");
        assert!(price(&"1000000000000".parse().unwrap(), &cfg).is_err());
        assert!(price(&"999999999999.99".parse().unwrap(), &cfg).is_ok());
        assert!(price(&"999999999999.99".parse().unwrap(),&json!({"recharge_fee_rate":0,"recharge_bonus_tiers":[{"threshold_cny":1,"bonus_percent":1}]})).is_err());
    }
}
