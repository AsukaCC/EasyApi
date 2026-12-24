//! The test principal owns only diagnostic receipts. It is never an auth subject.
//! Callers authorize real operators first and keep the target's own upstream credentials.
use crate::{Store, wallet::Amount};
use axum::http::Method;
use chrono::Utc;
use sqlx::SqliteConnection;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(crate) const ID: &str = "system-test";

#[derive(Clone, Copy)]
pub(crate) enum Purpose {
    Fingerprint,
    Connection,
    Quota,
    Billing,
    Moderation,
    Proxy,
    Smtp,
    Email,
    Storage,
    ImageStorage,
}

impl Purpose {
    fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::Fingerprint => ("fingerprint", "/admin/accounts/model-fingerprint"),
            Self::Connection => ("connection", "/admin/accounts/test"),
            Self::Quota => ("quota", "/admin/accounts/usage"),
            Self::Billing => ("billing", "/admin/accounts/upstream-billing-probe"),
            Self::Moderation => ("moderation", "/admin/risk-control/api-keys/test"),
            Self::Proxy => ("proxy", "/admin/proxies/test"),
            Self::Smtp => ("smtp", "/admin/settings/test-smtp"),
            Self::Email => ("email", "/admin/settings/send-test-email"),
            Self::Storage => ("storage", "/admin/backups/s3-config/test"),
            Self::ImageStorage => ("image_storage", "/admin/backups/image-storage/test"),
        }
    }
}

// Match router patterns, never a request body, header or caller-provided actor.
pub(crate) fn requires_session(method: &Method, path: &str) -> bool {
    match *method {
        Method::POST => {
            path.ends_with("/test")
                || matches!(
                    path,
                    "/api/v1/admin/settings/test-smtp"
                        | "/api/v1/admin/settings/send-test-email"
                        | "/api/v1/admin/proxies/{id}/quality-check"
                        | "/api/v1/admin/accounts/{id}/model-fingerprint"
                        | "/api/v1/admin/accounts/{id}/model-fingerprint/{job_id}/cancel"
                        | "/api/v1/admin/accounts/{id}/upstream-billing-probe"
                        | "/api/v1/admin/accounts/upstream-billing-probe/batch"
                        | "/api/v1/admin/accounts/monitor"
                )
        }
        Method::PUT => matches!(
            path,
            "/api/v1/admin/accounts/{id}/model-fingerprint/schedule"
                | "/api/v1/admin/accounts/{id}/upstream-billing-probe"
                | "/api/v1/admin/accounts/upstream-billing-probe/settings"
                | "/api/v1/admin/accounts/monitor"
        ),
        Method::GET => matches!(
            path,
            "/api/v1/admin/accounts/{id}/model-fingerprint/models"
                | "/api/v1/admin/accounts/{id}/model-fingerprint/api-keys"
        ),
        _ => false,
    }
}

// A direct test does not choose a customer route. Attribute it to a group
// only when the target belongs to a single active group.
pub(crate) async fn reporting_group(
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<String>, sqlx::Error> {
    Ok(sqlx::query_scalar("SELECT CASE WHEN count(*)=1 THEN min(g.id) END
        FROM upstream_account_groups ag JOIN managed_groups g ON g.id=ag.group_id
        WHERE ag.account_id=? AND g.platform='openai' AND g.deleted_at IS NULL AND g.status='active'")
        .bind(id).fetch_one(db).await?)
}

// Diagnostics may report arbitrary upstream data. Only model identifiers belong
// in the ledger. A provider error, URI, token or other free text is discarded.
fn model_name(raw: &str) -> Option<&str> {
    let name = raw.trim();
    let lower = name.to_ascii_lowercase();
    (!name.is_empty()
        && name.len() <= 200
        && !name.contains("://")
        && !["sk-", "sess-", "eyj", "adm_sc_", "bearer", "admin-"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || ".-_:/".contains(c)))
    .then_some(name)
}

pub(crate) struct Request<'a> {
    pub purpose: Purpose,
    pub account: Option<&'a str>,
    pub group: Option<&'a str>,
    pub model: Option<&'a str>,
    pub upstream_model: Option<&'a str>,
    pub upstream_path: Option<&'static str>,
    pub effort: Option<&'a str>,
    pub stream: bool,
    pub request_id: Option<&'a str>,
}

impl<'a> Request<'a> {
    pub fn new(purpose: Purpose) -> Self {
        Self {
            purpose,
            account: None,
            group: None,
            model: None,
            upstream_model: None,
            upstream_path: None,
            effort: None,
            stream: false,
            request_id: None,
        }
    }
    pub fn for_account(mut self, id: &'a str) -> Self {
        self.account = Some(id);
        self
    }
    pub async fn start(self, store: &Store) -> Result<Ticket, sqlx::Error> {
        self.start_on(&mut *store.0.acquire().await?).await
    }

    pub async fn start_on(self, db: &mut SqliteConnection) -> Result<Ticket, sqlx::Error> {
        let (purpose, endpoint) = self.purpose.fields();
        let id = Uuid::now_v7().to_string();
        let request = self
            .request_id
            .map(str::to_owned)
            .unwrap_or_else(|| format!("test:{id}"));
        let group = match (self.group, self.account) {
            (None, Some(id)) => reporting_group(db, id).await?,
            (other, _) => other.map(str::to_owned),
        };
        let rate = sqlx::query_scalar::<_,i64>(
            "INSERT INTO system_test_requests(id,actor_id,request_id,purpose,account_id,group_id,model,
             upstream_model,effort,endpoint,upstream_path,stream,created_us,rate_e4)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,
             coalesce((SELECT rate_units FROM upstream_account_data WHERE account_id=?5),10000)) RETURNING rate_e4"
        ).bind(&id).bind(ID).bind(&request).bind(purpose).bind(self.account).bind(group)
        .bind(self.model.and_then(model_name).unwrap_or("")).bind(self.upstream_model.and_then(model_name)).bind(self.effort)
        .bind(endpoint).bind(self.upstream_path).bind(self.stream).bind(chrono::DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros())
        .fetch_one(db).await?;
        Ok(Ticket {
            id,
            request_id: request,
            started: Instant::now(),
            rate,
            account: self.account.map(str::to_owned),
        })
    }
}

// Proxy connectivity checks are read-authorized WAL operations. Their result
// must remain available when another writer holds SQLite. Queue only the
// completed, non-billable receipt, never the outbound request or proxy details.
pub(crate) struct ProxyTest {
    id: String,
    start: Instant,
    created_us: i64,
}

impl ProxyTest {
    pub(crate) fn begin() -> Self {
        Self {
            id: Uuid::now_v7().to_string(),
            start: Instant::now(),
            created_us: chrono::DateTime::<Utc>::from(std::time::SystemTime::now())
                .timestamp_micros(),
        }
    }

    pub(crate) async fn finish(self, store: &Store, outcome: Outcome) -> Result<(), sqlx::Error> {
        let measured =
            chrono::DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let duration = self.start.elapsed().as_millis() as i64;
        let save = async move |store: &Store| {
            let (purpose, endpoint) = Purpose::Proxy.fields();
            sqlx::query("INSERT INTO system_test_requests(id,actor_id,request_id,purpose,model,endpoint,stream,
                created_us,measured_us,outcome,duration_ms)
                VALUES(?1,?2,'test:'||?1,?3,'',?4,0,?5,?6,?7,?8) ON CONFLICT(id) DO NOTHING")
                .bind(&self.id).bind(ID).bind(purpose).bind(endpoint).bind(self.created_us)
                .bind(measured).bind(outcome.name()).bind(duration).execute(&store.0).await
        };
        fn busy(error: &sqlx::Error) -> bool {
            error
                .as_database_error()
                .and_then(|e| e.code())
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|v| matches!(v & 255, 5 | 6))
        }
        match save(store).await {
            Ok(_) => Ok(()),
            Err(error) if busy(&error) => {
                static RETRIES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
                let permit = RETRIES.try_acquire().map_err(|_| error)?;
                let store = store.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    for delay in [100, 500, 2000, 5000] {
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        match save(&store).await {
                            Ok(_) => return,
                            Err(e) if busy(&e) => continue,
                            Err(_) => break,
                        }
                    }
                    store.log_warning(
                        "system.tests",
                        "Failed to save a deferred proxy measurement",
                    );
                });
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

pub(crate) struct Ticket {
    id: String,
    pub request_id: String,
    started: Instant,
    rate: i64,
    account: Option<String>,
}

// Use the latest cumulative counters for both diagnostics and attribution.
// Only the numeric usage fields and a checked model name survive the request.
#[derive(Default)]
pub(crate) struct Meter {
    pub input: u64,
    pub output: u64,
    pub read: u32,
    pub write: u32,
    pub model: Option<String>,
    reported_input: u64,
    separate_cached_input: bool,
}
impl Meter {
    pub(crate) fn observe(&mut self, doc: &serde_json::Value, safe: impl Fn(&str) -> bool) {
        let mut reported = doc;
        for name in ["response", "message"] {
            if reported[name].is_object() {
                reported = &reported[name];
            }
        }
        if let Some(model) = reported["model"].as_str().filter(|s| !s.is_empty()) {
            self.model = safe(model).then(|| model.chars().take(200).collect());
        }
        let usage = &reported["usage"];
        let count = |key: &str| usage[key].as_u64();
        if let Some(total) = count("prompt_tokens").or_else(|| count("input_tokens")) {
            self.reported_input = total;
        }
        if let Some(output) = count("completion_tokens").or_else(|| count("output_tokens")) {
            self.output = output;
        }
        for name in ["input_tokens_details", "prompt_tokens_details"] {
            if let Some(read) = usage[name]["cached_tokens"].as_u64() {
                self.read = read.try_into().unwrap_or(u32::MAX);
            }
        }
        // Responses reports a total including cached input. Claude reports fresh input separately.
        if let Some(read) = count("cache_read_input_tokens") {
            self.read = read.try_into().unwrap_or(u32::MAX);
            self.separate_cached_input = true;
        }
        self.input = if !self.separate_cached_input {
            self.reported_input.saturating_sub(self.read.into())
        } else {
            self.reported_input
        };
        if let Some(write) = count("cache_creation_input_tokens") {
            self.write = write.try_into().unwrap_or(u32::MAX);
        }
    }
}

#[derive(Default)]
pub(crate) struct Usage {
    pub input: u64,
    pub output: u64,
    pub read: u32,
    pub write: u32,
    pub first_ms: Option<i64>,
    pub response_model: Option<String>,
    pub base: Amount,
    pub meter_account: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Success,
    Failed,
    Timeout,
    Cancelled,
}
impl Outcome {
    pub fn from_success(success: bool) -> Self {
        if success { Self::Success } else { Self::Failed }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failed => "failed",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
        }
    }
}

impl Ticket {
    pub async fn finish(self, store: &Store, outcome: Outcome) -> Result<(), sqlx::Error> {
        self.record(store, outcome, self.started.elapsed(), Usage::default())
            .await
    }

    // The one-way state change and optional upstream quota update are atomic.
    // Tests never enter the wallet, referral, key or customer settlement paths.
    pub async fn record(
        &self,
        store: &Store,
        outcome: Outcome,
        elapsed: Duration,
        usage: Usage,
    ) -> Result<(), sqlx::Error> {
        let at = chrono::DateTime::<Utc>::from(std::time::SystemTime::now());
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let input = i64::try_from(usage.input)
            .map_err(|_| sqlx::Error::Protocol("invalid test input usage".into()))?;
        let output = i64::try_from(usage.output)
            .map_err(|_| sqlx::Error::Protocol("invalid test output usage".into()))?;
        let saved=sqlx::query(
            "UPDATE system_test_requests SET outcome=?,measured_us=?,duration_ms=?,first_token_ms=?,
             input_tokens=?,output_tokens=?,cache_read=?,cache_create=?,response_model=?,base_cost=?
             WHERE id=? AND actor_id=? AND measured_us IS NULL"
        ).bind(outcome.name()).bind(at.timestamp_micros()).bind(elapsed.as_millis() as i64)
        .bind(usage.first_ms).bind(input).bind(output)
        .bind(usage.read).bind(usage.write).bind(usage.response_model.as_deref().and_then(model_name))
        .bind(usage.base.text()).bind(&self.id).bind(ID).execute(&mut *tx).await?;
        if saved.rows_affected() == 1 && usage.meter_account {
            let value = usage
                .base
                .units()
                .checked_mul(i128::from(self.rate))
                .and_then(|v| v.checked_add(5000))
                .and_then(|v| Amount::from_units(v / 10000))
                .ok_or(sqlx::Error::Protocol("invalid test quota amount".into()))?;
            let account = self.account.as_deref().ok_or(sqlx::Error::RowNotFound)?;
            crate::accounts::quota::charge(&mut tx, store, account, value, at)
                .await
                .map_err(|_| sqlx::Error::Protocol("failed to update test account quota".into()))?;
        }
        tx.commit().await
    }
}

// A dropped SSE client, failed worker or process restart must not replay an upstream test.
pub(crate) async fn expire(store: &Store) -> Result<(), sqlx::Error> {
    let stale = chrono::DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
        - 15 * 60 * 1_000_000;
    sqlx::query(
        "UPDATE system_test_requests SET outcome='interrupted',measured_us=created_us
        WHERE measured_us IS NULL AND created_us<?",
    )
    .bind(stale)
    .execute(&store.0)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_labels_discard_non_model_values() {
        for bad in [
            "",
            "sk-example",
            "Bearer value",
            "https://example.test/",
            "s3://bucket",
            "a@b",
            "text with spaces",
        ] {
            assert_eq!(model_name(bad), None);
        }
        assert_eq!(
            model_name(" partner/gpt-6.2-sol:v1 "),
            Some("partner/gpt-6.2-sol:v1")
        );
    }

    #[tokio::test]
    async fn system_receipts_are_one_way_and_pending_requests_expire_without_replay() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).await.unwrap();
        let ticket = Request::new(Purpose::Proxy).start(&store).await.unwrap();
        let mut retry = Request::new(Purpose::Proxy);
        retry.request_id = Some(&ticket.request_id);
        assert!(retry.start(&store).await.is_err());
        sqlx::query("UPDATE system_test_requests SET created_us=0 WHERE id=?")
            .bind(&ticket.id)
            .execute(&store.0)
            .await
            .unwrap();
        expire(&store).await.unwrap();
        ticket
            .record(
                &store,
                Outcome::Success,
                Duration::ZERO,
                Usage {
                    input: 4,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let row: (String, i64) =
            sqlx::query_as("SELECT outcome,input_tokens FROM system_test_requests WHERE id=?")
                .bind(&ticket.id)
                .fetch_one(&store.0)
                .await
                .unwrap();
        assert_eq!(row, ("interrupted".into(), 0));
        assert!(
            sqlx::query("INSERT INTO system_test_account(id) VALUES('someone')")
                .execute(&store.0)
                .await
                .is_err()
        );
    }
}
