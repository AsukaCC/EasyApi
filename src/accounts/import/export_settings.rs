//! Reconcile a source-bound account with the fixed exporter's scheduling and billing settings.
use super::{Error, Result};
use axum::http::StatusCode;
use serde_json::{Number, Value};
use sqlx::SqliteConnection;

const CONFLICT: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_ACCOUNT_SETTINGS_CONFLICT",
    "Account concurrency, priority, rate, expiry or auto-pause differs from the source snapshot",
);

#[derive(sqlx::FromRow)]
struct Settings {
    concurrency: i64,
    priority: i64,
    rate_multiplier: String,
    expires_at: Option<i64>,
    auto_pause: bool,
}
impl Settings {
    fn rate_units(&self) -> Result<i64> {
        self.rate_multiplier
            .parse::<Number>()
            .ok()
            .and_then(|n| crate::groups::account_rate(&n))
            .ok_or(CONFLICT)
    }
}

async fn snapshot(db: &mut SqliteConnection, source: &str) -> Result<Option<Settings>> {
    let saved = sqlx::query_as::<_, Settings>(
        "SELECT concurrency, priority, rate_multiplier, expires_at, auto_pause
         FROM legacy_account_export_settings WHERE account_id=?",
    )
    .bind(source)
    .fetch_optional(&mut *db)
    .await?;
    if saved.is_none()
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM legacy_account_export_manifest)",
        )
        .fetch_one(db)
        .await?
    {
        return Err(Error::ProxyFailure(
            StatusCode::SERVICE_UNAVAILABLE,
            "MIGRATION_ACCOUNT_SETTINGS_INCONSISTENT",
            "The source account is missing from the settings inventory",
        ));
    }
    Ok(saved)
}

pub(super) async fn restore_missing(
    db: &mut SqliteConnection,
    source: &str,
    row: &mut Value,
) -> Result<()> {
    let Some(fields) = row.as_object_mut() else {
        return Ok(());
    };
    let Some(s) = snapshot(db, source).await? else {
        return Ok(());
    };
    // These PostgreSQL columns are non-null. Older JSON may omit them or carry null.
    for (name, value) in [
        (
            "rate_multiplier",
            crate::groups::account_rate_number(s.rate_units()?).into(),
        ),
        ("priority", Value::from(s.priority)),
        ("concurrency", s.concurrency.into()),
        ("auto_pause_on_expired", s.auto_pause.into()),
    ] {
        if fields.get(name).is_none_or(Value::is_null) {
            fields.insert(name.into(), value);
        }
    }
    // The Go exporter omits expires_at for an unlimited account. Both missing and
    // explicit null must reach the comparison as no deadline.
    Ok(())
}

pub(super) async fn differences(
    db: &mut SqliteConnection,
    source: &str,
    destination: &str,
) -> Result<Option<Vec<&'static str>>> {
    let Some(s) = snapshot(db, source).await? else {
        return Ok(None);
    };
    let (concurrency,priority,rate,expires_at,auto_pause): (i64,i64,i64,Option<i64>,bool) =
        sqlx::query_as("SELECT concurrency,priority,rate_units,expires_at,auto_pause FROM upstream_account_data WHERE account_id=?")
            .bind(destination).fetch_one(db).await?;
    Ok(Some(
        [
            ("concurrency", s.concurrency != concurrency),
            ("priority", s.priority != priority),
            ("rate_multiplier", s.rate_units()? != rate),
            ("expires_at", s.expires_at != expires_at),
            ("auto_pause_on_expired", s.auto_pause != auto_pause),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect(),
    ))
}

pub(super) async fn verify_new(
    db: &mut SqliteConnection,
    source: &str,
    destination: &str,
) -> Result<()> {
    if differences(db, source, destination)
        .await?
        .is_some_and(|fields| !fields.is_empty())
    {
        return Err(CONFLICT);
    }
    Ok(())
}
