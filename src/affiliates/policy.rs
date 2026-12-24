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
pub(crate) struct Policy {
    pub rate: Amount,
    pub days: i64,
    pub cap: Amount,
}
impl Policy {
    pub(crate) fn effective_rate(&self, custom: Option<&str>) -> Amount {
        custom
            .and_then(|s| s.trim().parse().ok())
            .and_then(|n| fixed(&n, true))
            .unwrap_or(self.rate)
    }
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Policy, sqlx::Error> {
    let [rate, days, cap] = Store::AFFILIATE_POLICY_SETTINGS;
    let (rate,days,cap):(Option<String>,Option<String>,Option<String>)=sqlx::query_as(
        "SELECT (SELECT value FROM affiliate_reward_settings WHERE name=?),(SELECT value FROM affiliate_reward_settings WHERE name=?),(SELECT value FROM affiliate_reward_settings WHERE name=?)")
        .bind(rate).bind(days).bind(cap).fetch_one(db).await?;
    let amount = |s: Option<String>, percent| {
        s?.trim()
            .parse::<Number>()
            .ok()
            .and_then(|v| fixed(&v, percent))
    };
    Ok(Policy {
        // No implicit commission on a site without a saved rebate policy.
        rate: amount(rate, true).unwrap_or_default(),
        days: days
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0)
            .clamp(0, 3650),
        cap: amount(cap, false).unwrap_or_default(),
    })
}
