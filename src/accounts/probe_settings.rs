use super::usage_settings::Input;
use super::{Error, Result, Store};
use crate::{auth::Admin, proxies};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
};
use serde::Serialize;
use serde_json::json;

#[derive(Serialize, sqlx::FromRow)]
struct Settings {
    enabled: bool,
    interval_minutes: i64,
}

pub(super) async fn get(State(store): State<Store>, Admin(who): Admin) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    proxies::admin(&mut tx, &who).await?;
    let settings: Settings = sqlx::query_as(
        "SELECT enabled,interval_minutes FROM billing_probe_settings WHERE singleton=1",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(proxies::success(json!(settings)))
}

pub(super) async fn put(
    State(store): State<Store>,
    Admin(who): Admin,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let settings = serde_json::from_slice::<Option<Input<false>>>(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?
        .unwrap_or_default();
    let interval = settings.interval_minutes.unwrap_or_default();
    if !(5..=1440).contains(&interval) {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "INVALID_UPSTREAM_BILLING_PROBE_INTERVAL",
            "interval_minutes must be between 5 and 1440",
        ));
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    proxies::authorize_write(&mut tx, &who).await?;
    let saved: Settings = sqlx::query_as("UPDATE billing_probe_settings SET enabled=?,interval_minutes=? WHERE singleton=1 RETURNING enabled,interval_minutes")
        .bind(settings.enabled.unwrap_or(false)).bind(interval).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(proxies::success(json!(saved)))
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub const BILLING_PROBE_SETTINGS: &'static str = "upstream_billing_probe_settings";

    /// Apply the source reader's defaults and bounds to the unpublished candidate.
    pub async fn restore_billing_probe_settings(
        db: &mut sqlx::SqliteConnection,
    ) -> anyhow::Result<()> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM legacy_billing_probe_settings WHERE name=?")
                .bind(Self::BILLING_PROBE_SETTINGS)
                .fetch_optional(&mut *db)
                .await?;
        let input = match raw.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => serde_json::from_str::<Option<Input<false>>>(s)
                .map_err(|_| anyhow::anyhow!("invalid source billing probe settings"))?
                .unwrap_or_default(),
            _ => Input::default(),
        };
        let enabled = input.enabled.unwrap_or(true);
        let interval = input
            .interval_minutes
            .filter(|i| *i != 0)
            .unwrap_or(30)
            .clamp(5, 1440);
        let saved:Option<(bool,i64)>=sqlx::query_as("UPDATE billing_probe_settings SET enabled=?1,interval_minutes=?2
            WHERE singleton=1 AND ((enabled=1 AND interval_minutes=30) OR (enabled=?1 AND interval_minutes=?2))
            RETURNING enabled,interval_minutes").bind(enabled).bind(interval).fetch_optional(db).await?;
        anyhow::ensure!(
            saved == Some((enabled, interval)),
            "billing probe runner settings conflict"
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn candidate_runner_matches_source_defaults_bounds_and_invalid_values() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::open(&tmp.path().join("settings.sqlite"))
            .await
            .unwrap();
        for (raw, expected) in [
            (None, Some((true, 30))),
            (Some("null"), Some((true, 30))),
            (Some(r#"{"interval_minutes":0}"#), Some((true, 30))),
            (
                Some(r#"{"Enabled":false,"enabled":null,"interval_minutes":-1}"#),
                Some((false, 5)),
            ),
            (Some(r#"{"interval_minutes":1441}"#), Some((true, 1440))),
            (Some(r#"{"enabled":"false"}"#), None),
        ] {
            let mut tx = store.0.begin().await.unwrap();
            if let Some(raw) = raw {
                sqlx::query("INSERT INTO legacy_billing_probe_settings VALUES(?,?)")
                    .bind(Store::BILLING_PROBE_SETTINGS)
                    .bind(raw)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
            let result = Store::restore_billing_probe_settings(&mut tx).await;
            assert_eq!(result.is_ok(), expected.is_some());
            let actual: (bool, i64) = sqlx::query_as(
                "SELECT enabled,interval_minutes FROM billing_probe_settings WHERE singleton=1",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actual, expected.unwrap_or((true, 30)));
            tx.rollback().await.unwrap();
        }
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query(
            "UPDATE billing_probe_settings SET enabled=0,interval_minutes=55 WHERE singleton=1",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert!(
            Store::restore_billing_probe_settings(&mut tx)
                .await
                .is_err()
        );
        let actual: (bool, i64) = sqlx::query_as(
            "SELECT enabled,interval_minutes FROM billing_probe_settings WHERE singleton=1",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(actual, (false, 55));
    }
}
