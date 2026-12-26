use super::{Changes, Error};
use crate::{
    Store,
    affiliates::{policy, reward_config},
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Map<String, Value>, Error> {
    let mut fields = Map::new();
    let rules = policy::read(db).await?;
    fields.insert(Store::AFFILIATE_RATE.into(), rules.rate.number().into());
    fields.insert(Store::AFFILIATE_CAP.into(), rules.cap.number().into());
    fields.insert("affiliate_rebate_recipient".into(), "inviter".into());
    fields.insert(
        "affiliate_rebate_freeze_hours".into(),
        policy::FREEZE_HOURS.into(),
    );
    for (name, amount) in Store::AFFILIATE_REWARD_SETTINGS
        .into_iter()
        .zip(reward_config(db).await?)
    {
        fields.insert(name.into(), amount.number().into());
    }
    Ok(fields)
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    changes: &Changes,
    before: &Map<String, Value>,
) -> Result<Vec<&'static str>, Error> {
    let mut updates = Vec::new();
    for (key, value) in [
        (Store::AFFILIATE_RATE, &changes.affiliate_rebate_rate),
        (
            Store::AFFILIATE_CAP,
            &changes.affiliate_rebate_per_invitee_cap,
        ),
    ] {
        if let Some(value) = value {
            let amount =
                policy::fixed(value, key == Store::AFFILIATE_RATE).ok_or(Error::BadInput)?;
            updates.push((key, amount));
        }
    }
    let sides = [
        (
            &changes.affiliate_inviter_binding_reward_points,
            "Inviter binding reward points must be between 0 and 1000000000",
        ),
        (
            &changes.affiliate_invitee_binding_reward_points,
            "Invitee binding reward points must be between 0 and 1000000000",
        ),
    ];
    for (name, (points, message)) in Store::AFFILIATE_REWARD_SETTINGS.into_iter().zip(sides) {
        if let Some(value) = points {
            let amount = policy::fixed(value, false)
                .filter(|n| !value.as_str().starts_with('-') && *n <= policy::max_reward())
                .ok_or(Error::BindingReward(message))?;
            updates.push((name, amount));
        }
    }
    let mut changed = Vec::new();
    for (name, amount) in updates {
        if before[name] != Value::Number(amount.number()) {
            sqlx::query(
                "INSERT INTO affiliate_reward_settings(name,value) VALUES(?,?)
                ON CONFLICT(name) DO UPDATE SET value=excluded.value",
            )
            .bind(name)
            .bind(amount.text())
            .execute(&mut *db)
            .await?;
            changed.push(name);
        }
    }
    Ok(changed)
}
