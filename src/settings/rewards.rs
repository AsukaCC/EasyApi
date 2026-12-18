use super::{Changes, Error};
use crate::{Store, decimal::Decimal, wallet::Amount};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Map<String, Value>, Error> {
    let mut fields = Map::new();
    let policy = crate::affiliates::policy::read(db).await?;
    let [rate, days, cap] = Store::AFFILIATE_POLICY_SETTINGS;
    fields.insert(rate.into(), policy.rate.number().into());
    fields.insert(days.into(), policy.days.into());
    fields.insert(cap.into(), policy.cap.number().into());
    fields.insert("affiliate_rebate_recipient".into(), "inviter".into());
    fields.insert("affiliate_rebate_freeze_hours".into(), 168.into());
    let (dedicated, legacy, admin_recharge): (Option<String>, Option<String>, bool) = sqlx::query_as(
        "SELECT (SELECT value FROM affiliate_reward_settings WHERE name=?),
                (SELECT value FROM registration_settings WHERE name='bonus_balance_default_validity_days'),
                EXISTS(SELECT 1 FROM wallet_recharge_policy WHERE admin_rebate_enabled=1)",
    )
    .bind(Store::AFFILIATE_TRANSFER_VALIDITY)
    .fetch_one(&mut *db).await?;
    let validity = [dedicated, legacy]
        .into_iter()
        .flatten()
        .filter_map(|raw| raw.trim().parse::<i64>().ok())
        .find(|days| *days > 0)
        .unwrap_or(90)
        .min(3650);
    fields.insert(Store::AFFILIATE_TRANSFER_VALIDITY.into(), validity.into());
    fields.insert(
        "affiliate_admin_recharge_enabled".into(),
        admin_recharge.into(),
    );
    let config = crate::affiliates::reward_config(db).await?;
    for (keys, (units, days)) in Store::AFFILIATE_REWARD_SETTINGS.chunks_exact(2).zip(config) {
        let amount = Amount::from_units(units).ok_or(Error::Unavailable)?;
        fields.insert(keys[0].into(), Value::Number(amount.number()));
        fields.insert(keys[1].into(), json!(days));
    }
    Ok(fields)
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    changes: &Changes,
    before: &Map<String, Value>,
) -> Result<Vec<&'static str>, Error> {
    let mut changed = Vec::new();
    let [rate, days, cap] = Store::AFFILIATE_POLICY_SETTINGS;
    let mut policy_updates = Vec::new();
    for (key, value) in [
        (rate, &changes.affiliate_rebate_rate),
        (cap, &changes.affiliate_rebate_per_invitee_cap),
    ] {
        if let Some(value) = value {
            let amount =
                crate::affiliates::policy::fixed(value, key == rate).ok_or(Error::BadInput)?;
            policy_updates.push((key, Value::Number(amount.number()), amount.text()));
        }
    }
    if let Some(n) = changes.affiliate_rebate_duration_days {
        let n = n.clamp(0, 3650);
        policy_updates.push((days, json!(n), n.to_string()));
    }
    if let Some(days) = changes.affiliate_transfer_validity_days {
        if !(1..=3650).contains(&days) {
            return Err(Error::BindingReward(
                "Affiliate transfer validity must be between 1 and 3650 days",
            ));
        }
        // An explicit value pins the policy even when it matches the inherited setting.
        policy_updates.push((
            Store::AFFILIATE_TRANSFER_VALIDITY,
            json!(days),
            days.to_string(),
        ));
    }
    if let Some(enabled) = changes.affiliate_admin_recharge_enabled
        && before["affiliate_admin_recharge_enabled"] != enabled
    {
        let updated = sqlx::query(
            "UPDATE wallet_recharge_policy SET admin_rebate_enabled=? WHERE singleton=1",
        )
        .bind(enabled)
        .execute(&mut *db)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(Error::Unavailable);
        }
        changed.push("affiliate_admin_recharge_enabled");
    }
    for (key, value, stored) in policy_updates {
        sqlx::query("INSERT INTO affiliate_reward_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .bind(key).bind(stored).execute(&mut *db).await?;
        if before[key] != value {
            changed.push(key);
        }
    }
    let sides = [
        (
            changes.affiliate_inviter_binding_reward_points,
            changes.affiliate_inviter_binding_reward_validity_days,
            "Inviter binding reward points must be between 0 and 1000000000",
            "Inviter binding reward validity must be between 1 and 3650 days",
        ),
        (
            changes.affiliate_invitee_binding_reward_points,
            changes.affiliate_invitee_binding_reward_validity_days,
            "Invitee binding reward points must be between 0 and 1000000000",
            "Invitee binding reward validity must be between 1 and 3650 days",
        ),
    ];
    for (keys, (points, days, points_error, days_error)) in
        Store::AFFILIATE_REWARD_SETTINGS.chunks_exact(2).zip(sides)
    {
        let mut positive = before[keys[0]].as_f64().is_some_and(|n| n > 0.0);
        let mut updates = Vec::new();
        if let Some(value) = points {
            if !(0.0..=1_000_000_000.0).contains(&value) {
                return Err(Error::BindingReward(points_error));
            }
            let amount = value
                .to_string()
                .parse()
                .ok()
                .and_then(|n| Decimal::magnitude(&n))
                .and_then(|d| d.units(8))
                .and_then(Amount::from_units)
                .ok_or(Error::BadInput)?;
            positive = amount > Amount::default();
            updates.push((keys[0], Value::Number(amount.number()), amount.text()));
        }
        if let Some(value) = days {
            if positive && !(1..=3650).contains(&value) {
                return Err(Error::BindingReward(days_error));
            }
            let valid = if value < 1 { 90 } else { value.min(3650) };
            updates.push((keys[1], json!(valid), valid.to_string()));
        }
        for (name, value, stored) in updates {
            sqlx::query("INSERT INTO affiliate_reward_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
                .bind(name).bind(stored).execute(&mut *db).await?;
            if before[name] != value {
                changed.push(name);
            }
        }
    }
    Ok(changed)
}
