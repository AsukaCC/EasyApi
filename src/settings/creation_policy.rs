use super::{Changes, Error, auth_sources};
use crate::{decimal::Decimal, user_directory, wallet::Amount};
use serde::Serialize;
use serde_json::{Number, Value};
use sqlx::SqliteConnection;

#[derive(Serialize)]
pub(super) struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    default_balance: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_subscriptions: Option<Value>,
    default_user_level_rule_ids: Vec<String>,
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Settings, Error> {
    let policy: Option<(String, String)> =
        sqlx::query_as("SELECT default_balance, subscriptions FROM effective_user_creation_policy")
            .fetch_optional(&mut *db)
            .await?;
    let (default_balance, default_subscriptions) = if let Some((balance, subscriptions)) = policy {
        let amount = Amount::canonical(&balance).ok_or(Error::Unavailable)?;
        let items = serde_json::from_str(&subscriptions).map_err(|_| Error::Unavailable)?;
        (Some(amount.number()), Some(items))
    } else {
        (None, None)
    };
    let default_user_level_rule_ids =
        sqlx::query_scalar("SELECT id FROM user_level_rules WHERE is_default=1")
            .fetch_all(db)
            .await?;
    Ok(Settings {
        default_balance,
        default_subscriptions,
        default_user_level_rule_ids,
    })
}

async fn store_setting(db: &mut SqliteConnection, name: &str, value: String) -> Result<(), Error> {
    sqlx::query("INSERT INTO registration_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
        .bind(name).bind(value).execute(db).await?;
    Ok(())
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    changes: &Changes,
) -> Result<Vec<&'static str>, Error> {
    let mut fields = Vec::new();
    if let Some(number) = &changes.default_balance {
        let current = before.default_balance.as_ref().ok_or(Error::Directory(
            user_directory::Error::CreatePolicyUnavailable,
        ))?;
        let balance = if number.as_str().starts_with('-') {
            Amount::default()
        } else {
            Decimal::magnitude(number)
                .and_then(|d| d.units(8))
                .and_then(Amount::from_units)
                .ok_or(Error::BadInput)?
        };
        if balance.number() != *current {
            store_setting(db, "default_balance", balance.text()).await?;
            fields.push("default_balance");
        }
    }
    if let Some(items) = &changes.default_subscriptions {
        let current = before
            .default_subscriptions
            .as_ref()
            .ok_or(Error::Directory(
                user_directory::Error::CreatePolicyUnavailable,
            ))?;
        let normalized = auth_sources::validated_subscriptions(db, items, true).await?;
        if normalized != *current {
            store_setting(db, "default_subscriptions", normalized.to_string()).await?;
            fields.push("default_subscriptions");
        }
    }
    if let Some(ids) = &changes.default_user_level_rule_ids {
        let [id] = ids.as_slice() else {
            return Err(Error::AuthSource(
                "USER_LEVEL_RULE_ASSIGNMENT_INVALID",
                "invalid user level rule assignment: exactly one default rule is required".into(),
                None,
            ));
        };
        let normalized = user_directory::select_default_rule(db, id)
            .await
            .map_err(Error::Directory)?;
        if before.default_user_level_rule_ids != [normalized] {
            fields.push("default_user_level_rule_ids");
        }
    }
    Ok(fields)
}
