use crate::{Store, decimal::Decimal, wallet::Amount};
use serde_json::Number;
use sqlx::SqliteConnection;

pub(crate) fn fixed(value: &Number, percent: bool) -> Option<Amount> {
    if value.as_str().starts_with('-') {
        return Some(Amount::default());
    }
    let decimal = Decimal::magnitude(value)?;
    if percent && decimal.point > 3 {
        return Amount::from_units(10_000_000_000);
    }
    let units = decimal.units(8)?;
    Amount::from_units(if percent {
        units.min(10_000_000_000)
    } else {
        units
    })
}
pub(crate) const FREEZE_HOURS: i64 = 168;

pub(crate) fn max_reward() -> Amount {
    Amount::from_units(1_000_000_000 * 100_000_000).expect("binding reward limit fits the wallet")
}

pub(crate) struct Policy {
    pub invitations_ready: bool,
    pub rate: Amount,
    pub cap: Amount,
}
impl Policy {
    /// Monetary incentives and optional invitations have separate availability.
    pub(crate) async fn configured(&self, db: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
        Ok(self.invitations_ready
            && (self.rate.units() > 0
                || super::reward_config(db)
                    .await?
                    .iter()
                    .any(|points| points.units() > 0)))
    }

    pub(crate) fn effective_rate(&self, custom: Option<&str>) -> Amount {
        custom
            .and_then(|s| s.trim().parse().ok())
            .and_then(|n| fixed(&n, true))
            .unwrap_or(self.rate)
    }
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Policy, sqlx::Error> {
    let (rate, cap, invitations_ready): (Option<String>, Option<String>, bool) = sqlx::query_as(
        "SELECT (SELECT value FROM affiliate_reward_settings WHERE name=?),
                (SELECT value FROM affiliate_reward_settings WHERE name=?),
                EXISTS(SELECT 1 FROM wallet_recharge_policy WHERE singleton=1)",
    )
    .bind(Store::AFFILIATE_RATE)
    .bind(Store::AFFILIATE_CAP)
    .fetch_one(db)
    .await?;
    let amount = |s: Option<String>, percent| {
        s?.trim()
            .parse::<Number>()
            .ok()
            .and_then(|v| fixed(&v, percent))
    };
    Ok(Policy {
        invitations_ready,
        // No implicit commission on a site without a saved rebate policy.
        rate: amount(rate, true).unwrap_or_default(),
        cap: amount(cap, false).unwrap_or_default(),
    })
}
