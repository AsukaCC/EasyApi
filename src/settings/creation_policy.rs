use super::{Changes, Error};
use crate::{decimal::Decimal, user_directory, wallet::Amount};
use serde::Serialize;
use serde_json::Number;
use sqlx::SqliteConnection;

#[derive(Serialize)]
pub(super) struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    default_balance: Option<Number>,
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Settings, Error> {
    let balance: Option<String> =
        sqlx::query_scalar("SELECT default_balance FROM effective_user_creation_policy")
            .fetch_optional(&mut *db)
            .await?;
    let default_balance = balance
        .map(|value| Amount::canonical(&value).map(|v| v.number()).ok_or(Error::Unavailable))
        .transpose()?;
    Ok(Settings {
        default_balance,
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
    Ok(fields)
}
