//! A rule is chosen at admission. Its wallet coverage and personal allowance
//! are read under the same write lock as the debit and the final receipt.
use super::{Amount, Charge};
use crate::groups::{FrozenDiscount, point_number, point_units};
use anyhow::{Context, ensure};
use bigdecimal::num_bigint::BigInt;
use num_traits::ToPrimitive;
use sqlx::SqliteConnection;

pub(in crate::personal_keys::gateway) struct Allocation {
    pub(in crate::personal_keys::gateway) cost: Amount,
    rate_e4: i64,
    pub(in crate::personal_keys::gateway) account_units: i128,
}

// Inputs are nonnegative. Keep the covered fraction rational until each
// monetary posting, including when a wallet or personal quota covers part of a call.
fn rounded(n: BigInt, d: &BigInt) -> anyhow::Result<i128> {
    ((n + d / 2u8) / d)
        .to_i128()
        .context("dynamic price exceeds precision")
}

pub(in crate::personal_keys::gateway) fn allocate(
    standard: i128,
    account: i128,
    rate_e8: i64,
    dynamic_base_e8: i64,
    coefficient: i128,
    funds: i128,
    allowance: Option<i128>,
) -> anyhow::Result<Allocation> {
    let static_scale = BigInt::from(100_000_000u64);
    let discount_scale = BigInt::from(1_000_000_000_000u64);
    ensure!(dynamic_base_e8 > 0, "invalid dynamic rate base");
    let discounted = BigInt::from(standard) * dynamic_base_e8 * coefficient;
    let mut denominator = discounted.clone();
    let mut covered = (BigInt::from(funds) * &discount_scale).min(denominator.clone());
    let mut allocated = rounded(&covered * account, &denominator)?;
    if let Some(cap) = allowance {
        if cap == 0 {
            covered = BigInt::from(0u8);
            allocated = 0;
        } else if allocated > cap {
            covered = BigInt::from(cap);
            denominator = BigInt::from(account);
            allocated = cap;
        }
    }
    let charge = rounded(&covered * discounted, &(&denominator * discount_scale))?.min(funds);
    let rest = (&denominator - &covered) * standard;
    // The pinned plan truncates an unallocated tail below 1e-10 after coverage.
    let remainder = if covered > 0.into() && &rest * 100u8 < denominator {
        0
    } else {
        rounded(rest * rate_e8, &(&denominator * static_scale))?
    };
    let cost = Amount::from_units(charge + remainder).context("dynamic charge out of range")?;
    let rate = rounded(
        BigInt::from(cost.units()) * 10_000u16,
        &BigInt::from(standard),
    )?;
    Ok(Allocation {
        cost,
        rate_e4: rate.try_into()?,
        account_units: allocated,
    })
}

pub(super) async fn settle(
    db: &mut SqliteConnection,
    c: &Charge,
    raw: &str,
    standard: Amount,
    account: Amount,
) -> anyhow::Result<(Amount, i64)> {
    let rule: FrozenDiscount = serde_json::from_str(raw)?;
    let group = c
        .group_id
        .as_deref()
        .context("missing dynamic rate group")?;
    ensure!(
        !rule.rule_id.trim().is_empty()
            && !rule.window_start.is_empty()
            && (100..10_000).contains(&rule.coefficient)
            && rule.quota.valid()
            && c.rate_e8 > 0
            && standard.units() > 0
            && account.units() >= 0,
        "invalid frozen dynamic rate"
    );
    let funds = if c.subscription_id.is_some() {
        0
    } else {
        let wallet = super::super::usage::wallet(db, &c.user_id)
            .await
            .ok()
            .context("wallet unavailable")?;
        let [recharge, bonus, ..] = wallet.amounts().context("invalid wallet balance")?;
        (recharge.units() + bonus.units()).max(0)
    };
    let mut used = 0;
    if funds > 0 {
        sqlx::query("INSERT INTO user_dynamic_rate_usage(user_id,group_id,rule_id,window_start,used_amount) VALUES(?,?,?,?,'0')
            ON CONFLICT(user_id,group_id,rule_id,window_start) DO NOTHING")
            .bind(&c.user_id).bind(group).bind(&rule.rule_id).bind(&rule.window_start).execute(&mut *db).await?;
        let stored:String = sqlx::query_scalar("SELECT used_amount FROM user_dynamic_rate_usage WHERE user_id=? AND group_id=? AND rule_id=? AND window_start=?")
            .bind(&c.user_id).bind(group).bind(&rule.rule_id).bind(&rule.window_start).fetch_one(&mut *db).await?;
        used = point_units(&stored, 8)
            .ok()
            .filter(|v| *v >= 0)
            .context("invalid dynamic usage")?;
    }
    let allowance = rule.quota.allowance(used);
    let result = allocate(
        standard.units(),
        account.units(),
        c.rate_e8,
        rule.dynamic_base_e8.unwrap_or(c.rate_e8),
        rule.coefficient,
        funds,
        allowance,
    )?;
    if result.account_units > 0 {
        let total = used + result.account_units;
        ensure!(total < 10i128.pow(20), "dynamic usage exceeds precision");
        let changed=sqlx::query("UPDATE user_dynamic_rate_usage SET used_amount=? WHERE user_id=? AND group_id=? AND rule_id=? AND window_start=?")
            .bind(point_number(total,8).to_string()).bind(&c.user_id).bind(group).bind(&rule.rule_id).bind(&rule.window_start).execute(db).await?;
        ensure!(changed.rows_affected() == 1, "dynamic quota missing");
    }
    Ok((result.cost, result.rate_e4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_dynamic_base_only_covers_the_personal_allowance() {
        // Half of the request costs 50 at group price × 0.5. The other half costs 80 at group × level.
        let result = allocate(100, 200, 160_000_000, 200_000_000, 5000, 500, Some(100)).unwrap();
        assert_eq!((result.cost.units(), result.account_units), (130, 100));
        let result = allocate(100, 200, 160_000_000, 200_000_000, 5000, 0, None).unwrap();
        assert_eq!((result.cost.units(), result.account_units), (160, 0));
    }

    #[test]
    fn realized_discount_depends_on_funded_points_and_personal_account_usage() {
        // 100 standard units, 200 account units, static rate 2, 50% discount.
        for (funds, cap, cost, rate, used) in [
            (100, None, 100, 10_000, 200),
            (25, None, 175, 17_500, 50),
            (100, Some(50), 175, 17_500, 50),
            (100, Some(0), 200, 20_000, 0),
            (0, None, 200, 20_000, 0),
        ] {
            let actual = allocate(100, 200, 200_000_000, 200_000_000, 5000, funds, cap).unwrap();
            assert_eq!(
                (actual.cost.units(), actual.rate_e4, actual.account_units),
                (cost, rate, used)
            );
        }
        // A zero-cost upstream can still give the user a discount.
        let free_account = allocate(3, 0, 100_000_000, 100_000_000, 5000, 2, Some(1)).unwrap();
        assert_eq!(
            (
                free_account.cost.units(),
                free_account.rate_e4,
                free_account.account_units
            ),
            (2, 6667, 0)
        );
    }
}
