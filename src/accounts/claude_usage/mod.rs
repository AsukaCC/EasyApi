//! The account page reads the provider's OAuth quota. Batch and passive reads use the saved sample.
mod windows;
use super::usage_cache::Binding;
use super::{
    Error, Result, check_destination, crypto, oauth_response, probe_account, session_window, weekly,
};
use crate::Store;
use axum::http::{StatusCode, header};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::time::{Duration, SystemTime};
use windows::{Report, Windows};
use zeroize::Zeroizing;

const URL: &str = "https://api.anthropic.com/api/oauth/usage";
const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "ACCOUNT_CHANGED",
    "Account changed during usage refresh",
);
const FAILED: Error = Error::ProxyFailure(
    StatusCode::INTERNAL_SERVER_ERROR,
    "UPSTREAM_ERROR",
    "Unable to read Anthropic account usage",
);

pub(crate) struct Source {
    account: probe_account::Account,
    token: Zeroizing<String>,
    binding: Binding,
}
impl Source {
    pub(crate) async fn load(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Self> {
        let account = probe_account::load(db, &store.1, id).await?;
        if account.platform != "anthropic" || account.kind != "oauth" {
            return Err(CHANGED);
        }
        let fields = crypto::open(&store.1, id, &account.envelope)?;
        if fields
            .extra
            .as_ref()
            .and_then(|e| e.get("synthetic_ui_test"))
            == Some(&Value::Bool(true))
        {
            return Err(CHANGED);
        }
        if fields.extra.as_ref().is_some_and(|extra| {
            let marker = extra.get("anti_degrade").unwrap_or(&Value::Null);
            extra.get("enable_tls_fingerprint") == Some(&Value::Bool(true))
                || (marker["enabled"] == true
                    && matches!(marker["mode"].as_str(), Some("legacy" | "mode1")))
                || (extra.get("anti_degradation") == Some(&Value::Bool(true))
                    && extra
                        .get("tls_fingerprint_builtin")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty()))
        }) {
            return Err(Error::ProxyFailure(
                StatusCode::NOT_IMPLEMENTED,
                "ACCOUNT_USAGE_TRANSPORT_UNAVAILABLE",
                "Configured account usage transport is unavailable",
            ));
        }
        let token = Zeroizing::new(
            fields
                .credentials
                .get("access_token")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        );
        let binding = Binding::new(store, &account, &fields.credentials)?;
        Ok(Self {
            account,
            token,
            binding,
        })
    }

    async fn fetch(&self) -> Result<Windows> {
        if self.token.is_empty() {
            return Err(Error::ProxyFailure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "no access token available",
            ));
        }
        let url = reqwest::Url::parse(URL).expect("fixed usage URL");
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("EasyApi/", env!("CARGO_PKG_VERSION")));
        if self.account.proxy_id.is_some() {
            let proxy = self.account.proxy.as_ref().ok_or(FAILED)?;
            builder = builder.proxy(proxy.route.clone());
        }
        let client = check_destination(builder, &url, false)
            .await
            .map_err(|_| FAILED)?
            .build()
            .map_err(|_| FAILED)?;
        let response = client
            .get(url)
            .bearer_auth(self.token.as_str())
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/json")
            .header("anthropic-beta", "oauth-2025-04-20")
            .send()
            .await
            .map_err(|_| FAILED)?;
        if response.status() != StatusCode::OK {
            return Err(Error::ClaudeUsageHttp(response.status().as_u16()));
        }
        Ok(oauth_response::read_json::<Report>(response, 1 << 20)
            .await
            .map_err(|_| FAILED)?
            .windows())
    }
}

#[derive(Clone)]
pub(crate) struct Sample {
    at: DateTime<Utc>,
    windows: Windows,
}
#[derive(Default)]
pub(crate) struct Cache(super::usage_cache::Cache<Result<Sample>, 1024>);
impl Cache {
    pub(crate) async fn read(&self, id: &str, source: &Source) -> Result<Sample> {
        self.0
            .read(
                id,
                &source.binding,
                false,
                async {
                    let at = SystemTime::now().into();
                    source.fetch().await.map(|windows| Sample { at, windows })
                },
                |result| Duration::from_secs(if result.is_ok() { 180 } else { 60 }),
            )
            .await?
    }
}

impl Sample {
    pub(crate) fn view(&self, now: DateTime<Utc>) -> Value {
        self.windows.view(now)
    }

    // Caller holds a writer transaction and has reauthorized this account after the HTTP request.
    pub(crate) async fn save(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        id: &str,
        before: &Source,
    ) -> Result<()> {
        let current = Source::load(store, db, id).await?;
        if current.binding != before.binding {
            return Err(CHANGED);
        }
        let observed = self.at.timestamp_micros();
        let updated: Option<String> = sqlx::query_scalar(
            "UPDATE upstream_account_data SET passive_observed_us=? WHERE account_id=?
            AND (passive_observed_us IS NULL OR passive_observed_us<?) RETURNING updated_at",
        )
        .bind(observed)
        .bind(id)
        .bind(observed)
        .fetch_optional(&mut *db)
        .await?;
        let Some(updated) = updated else {
            return Ok(());
        };
        let mut fields = crypto::open(&store.1, id, &current.account.envelope)?;
        let extra = fields.extra.get_or_insert_with(Default::default);
        session_window::merge_readings(extra, self.windows.passive_updates(), false, self.at);
        if self
            .windows
            .fable
            .as_ref()
            .is_some_and(|w| (0.0..95.0).contains(&w.percent))
        {
            session_window::recover_fable(db, id, extra, self.at).await?;
        }
        if let Some(reset) = self.windows.five.reset {
            let status: Option<String> = sqlx::query_scalar(
                "SELECT status FROM current_account_session_windows WHERE account_id=?",
            )
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
            .flatten();
            session_window::save(
                db,
                id,
                observed,
                Some((reset - chrono::Duration::hours(5)).timestamp_micros()),
                Some(reset.timestamp_micros()),
                status.as_deref().unwrap_or(""),
            )
            .await?;
        }
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(crypto::seal(&store.1, id, &fields)?)
            .bind(id)
            .execute(&mut *db)
            .await?;
        weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::dto::PrivateFields;
    use serde_json::json;

    #[tokio::test]
    async fn active_sample_updates_passive_windows_only_for_its_observation_and_binding() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("usage.sqlite")).await.unwrap();
        let mut tx = store.0.begin().await.unwrap();
        let id = "claude-fixture";
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let reset = now + chrono::Duration::hours(2);
        let later = now + chrono::Duration::days(6);
        let mut fields:PrivateFields=serde_json::from_value(json!({"credentials":{"access_token":"test-only"},"extra":{"unrelated":true,"model_rate_limits":{"claude-fable-5":{"rate_limit_reset_at":later,"reason":"anthropic_7d_oi_window_exhausted"}}}})).unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'usage','anthropic','oauth')").bind(id).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,fable_limit_until) VALUES(?,?,randomblob(32),'usage',0,1,1,10000,1,?)")
            .bind(id).bind(crypto::seal(&store.1,id,&fields).ok().unwrap()).bind(later.timestamp()).execute(&mut *tx).await.unwrap();
        assert!(matches!(
            Source::load(&store, &mut tx, id).await,
            Err(Error::AccountNotFound)
        ));
        crate::accounts::historical_fixture(&mut tx).await;
        let source = Source::load(&store, &mut tx, id).await.ok().unwrap();
        let report:Report=serde_json::from_value(json!({"five_hour":{"utilization":25,"resets_at":reset},"seven_day":{"utilization":75,"resets_at":later},
            "seven_day_sonnet":{"utilization":3,"resets_at":"invalid"},
            "limits":[{"kind":"weekly_scoped","group":"weekly","scope":{"model":{"display_name":"Fable"},"surface":"web"},"percent":99,"resets_at":later},
            {"kind":"weekly_scoped","group":"weekly","scope":{"model":{"display_name":"Fable"}},"percent":0,"resets_at":later}]})).unwrap();
        let sample = Sample {
            at: now,
            windows: report.windows(),
        };
        let view = sample.view(now);
        assert_eq!(view["five_hour"]["remaining_seconds"], 7200);
        assert_eq!(view["seven_day_fable"]["utilization"], 0.);
        assert!(view["seven_day_sonnet"]["resets_at"].is_null());
        sample
            .save(&store, &mut tx, id, &source)
            .await
            .ok()
            .unwrap();
        let (start, end): (i64, i64) = sqlx::query_as(
            "SELECT start_us,end_us FROM current_account_session_windows WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            (start, end),
            (
                (reset - chrono::Duration::hours(5)).timestamp_micros(),
                reset.timestamp_micros()
            )
        );
        let (bytes, limit): (Vec<u8>, Option<i64>) = sqlx::query_as(
            "SELECT envelope,fable_limit_until FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert!(limit.is_none());
        let saved = crypto::open(&store.1, id, &bytes)
            .ok()
            .unwrap()
            .extra
            .unwrap();
        assert_eq!(saved["session_window_utilization"], 0.25);
        assert_eq!(saved["passive_usage_7d_utilization"], 0.75);
        assert!(saved["model_rate_limits"].get("claude-fable-5").is_none());
        assert_eq!(saved["unrelated"], true);
        let stale = Sample {
            at: now - chrono::Duration::seconds(1),
            windows: Report::default().windows(),
        };
        stale.save(&store, &mut tx, id, &source).await.ok().unwrap();
        let after: Vec<u8> =
            sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(bytes, after);
        fields
            .credentials
            .insert("access_token".into(), "rotated-test-only".into());
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(crypto::seal(&store.1, id, &fields).ok().unwrap())
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(matches!(
            sample.save(&store, &mut tx, id, &source).await,
            Err(Error::ProxyFailure(StatusCode::CONFLICT, ..))
        ));
    }
}
