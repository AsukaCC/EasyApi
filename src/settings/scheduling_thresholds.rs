use super::Error;
use crate::Store;
use serde_json::value::RawValue;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(crate) type Thresholds = BTreeMap<String, i64>;
type Stored = BTreeMap<String, Box<RawValue>>;
const DEFAULT: i64 = 100;

impl Store {
    pub const ACCOUNT_SCHEDULING_THRESHOLDS: &'static str = "account_scheduling_thresholds";
}

async fn stored(db: &mut SqliteConnection) -> sqlx::Result<Option<Stored>> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT value FROM scheduling_threshold_settings WHERE name=?")
            .bind(Store::ACCOUNT_SCHEDULING_THRESHOLDS)
            .fetch_optional(db)
            .await?;
    // Distinguish an absent setting from a damaged archive that must not be overwritten.
    Ok(match raw {
        None => Some(Stored::new()),
        Some(raw) => serde_json::from_str(&raw).ok(),
    })
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Thresholds, sqlx::Error> {
    let threshold = stored(db)
        .await?
        .and_then(|values| serde_json::from_str::<i64>(values.get("openai")?.get()).ok())
        .filter(|n| (1..=100).contains(n))
        .unwrap_or(DEFAULT);
    Ok(Thresholds::from([("openai".into(), threshold)]))
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    input: &BTreeMap<String, Option<i64>>,
    previous: &Thresholds,
) -> Result<bool, Error> {
    if input.keys().any(|key| key != "openai") {
        return Err(Error::SchedulingThreshold(
            "only openai is supported".into(),
        ));
    }
    let threshold = input
        .get("openai")
        .copied()
        .unwrap_or(Some(DEFAULT))
        .filter(|n| (1..=100).contains(n))
        .ok_or_else(|| {
            Error::SchedulingThreshold(
                "platform scheduling threshold must be between 1 and 100".into(),
            )
        })?;
    let mut values = stored(db).await?.ok_or(Error::Unavailable)?;
    values.insert(
        "openai".into(),
        serde_json::value::to_raw_value(&threshold).map_err(|_| Error::Unavailable)?,
    );
    let raw = serde_json::to_string(&values).map_err(|_| Error::Unavailable)?;
    sqlx::query("INSERT INTO scheduling_threshold_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
        .bind(Store::ACCOUNT_SCHEDULING_THRESHOLDS).bind(raw).execute(db).await?;
    Ok(previous.get("openai") != Some(&threshold))
}
