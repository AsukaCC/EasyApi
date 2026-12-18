// Go's encoding/json emits struct fields in declaration order. The order below
// follows DataImportRequest in account_data.go at the pinned upstream revision.
use super::{Error, ImportTransaction, Result, Store};
use crate::{
    accounts::go_json,
    proxies::{ACCOUNT_FIELDS, Bundle, Outcome, PROXY_FIELDS, fold_backup_fields, null_default},
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

#[derive(Serialize)]
struct Request {
    data: Data,
    skip_default_group_bind: Option<bool>,
}

type Data = Bundle<Proxy, Account>;

fn zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Proxy {
    #[serde(deserialize_with = "null_default")]
    proxy_key: String,
    #[serde(deserialize_with = "null_default")]
    name: String,
    #[serde(deserialize_with = "null_default")]
    protocol: String,
    #[serde(deserialize_with = "null_default")]
    host: String,
    #[serde(deserialize_with = "null_default")]
    port: i64,
    #[serde(
        deserialize_with = "null_default",
        skip_serializing_if = "String::is_empty"
    )]
    username: String,
    #[serde(
        deserialize_with = "null_default",
        skip_serializing_if = "String::is_empty"
    )]
    password: String,
    #[serde(deserialize_with = "null_default")]
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    #[serde(
        deserialize_with = "null_default",
        skip_serializing_if = "String::is_empty"
    )]
    fallback_mode: String,
    #[serde(
        deserialize_with = "null_default",
        skip_serializing_if = "String::is_empty"
    )]
    backup_proxy_name: String,
    #[serde(deserialize_with = "null_default", skip_serializing_if = "zero")]
    expiry_warn_days: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Account {
    #[serde(deserialize_with = "null_default")]
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    #[serde(deserialize_with = "null_default")]
    platform: String,
    #[serde(rename = "type", deserialize_with = "null_default")]
    kind: String,
    credentials: Option<Map<String, Value>>,
    #[serde(
        deserialize_with = "null_default",
        skip_serializing_if = "Map::is_empty"
    )]
    extra: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proxy_key: Option<String>,
    #[serde(deserialize_with = "null_default")]
    concurrency: i64,
    #[serde(deserialize_with = "null_default")]
    priority: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    rate_multiplier: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    auto_pause_on_expired: Option<bool>,
}

fn source_request(raw: &str, skip: Option<bool>) -> Option<Request> {
    fn row<T: serde::de::DeserializeOwned>(mut value: Value, fields: &[&str]) -> Option<T> {
        if value.is_null() {
            value = Value::Object(Map::new());
        }
        fold_backup_fields(&mut value, fields).ok()?;
        serde_json::from_value(value).ok()
    }

    let wire: Bundle<Value, Value> = serde_json::from_str(raw).ok()?;
    let mut data = Data {
        proxies: wire
            .proxies
            .into_iter()
            .map(|v| row(v, PROXY_FIELDS))
            .collect::<Option<_>>()?,
        accounts: wire
            .accounts
            .into_iter()
            .map(|v| row(v, ACCOUNT_FIELDS))
            .collect::<Option<_>>()?,
        kind: wire.kind,
        version: wire.version,
        exported_at: wire.exported_at,
        skipped_shadows: wire.skipped_shadows,
    };
    for account in &mut data.accounts {
        for map in account
            .credentials
            .iter_mut()
            .chain(std::iter::once(&mut account.extra))
        {
            map.sort_keys();
            map.values_mut().try_for_each(go_json::normalize_numbers)?;
        }
        if let Some(n) = account.rate_multiplier.take() {
            let mut number = Value::Number(n);
            go_json::normalize_numbers(&mut number)?;
            account.rate_multiplier = number.as_number().cloned();
        }
    }
    Some(Request {
        data,
        skip_default_group_bind: skip,
    })
}

fn fingerprint(actor: &str, request: &Request) -> Option<String> {
    let encoded = go_json::encode(request)?;
    let mut digest = Sha256::new();
    digest.update(b"POST\n/api/v1/admin/accounts/data\n");
    digest.update(actor);
    digest.update(b"\n");
    digest.update(encoded);
    Some(hex::encode(digest.finalize()))
}

// The Go handler returns exactly one result per input row. A missing backup proxy
// can add a warning even when creation succeeds or also produces a failure.
fn receipt_totals(outcome: &Outcome) -> Option<(usize, usize)> {
    let accounts = outcome
        .account_created
        .checked_add(outcome.account_failed)?;
    let proxies = outcome
        .proxy_created
        .checked_add(outcome.proxy_reused)?
        .checked_add(outcome.proxy_failed)?;
    let mut account_errors = 0;
    let mut proxy_notes: usize = 0;
    for error in &outcome.errors {
        match error["kind"].as_str()? {
            "account" => account_errors += 1,
            "proxy" => proxy_notes += 1,
            _ => return None,
        }
    }
    (account_errors == outcome.account_failed
        && proxy_notes >= outcome.proxy_failed
        && proxy_notes - outcome.proxy_failed <= proxies)
        .then_some((proxies, accounts))
}

impl Store {
    #[cfg(feature = "legacy-postgres")]
    pub fn account_import_confirmation(raw: &str) -> Option<String> {
        if raw.trim().is_empty() {
            return Some("{}".into());
        }
        let value: Value = serde_json::from_str(raw).ok()?;
        if value.as_object()?.is_empty() {
            return Some("{}".into());
        }
        let mut outcome: Outcome = serde_json::from_value(value).ok()?;
        receipt_totals(&outcome)?;
        for error in &mut outcome.errors {
            *error = serde_json::json!({
                "kind": error["kind"],
                "message": "See the original import report for details"
            });
        }
        serde_json::to_string(&outcome).ok()
    }

    pub const LEGACY_ACCOUNT_IMPORT_SCOPE: &'static str = "admin.accounts.import_data";
}

#[derive(sqlx::FromRow)]
struct Receipt {
    fingerprint: String,
    status: String,
    locked_us: Option<i64>,
    outcome: Option<String>,
}

const UNAVAILABLE: Error = Error::ProxyFailure(
    StatusCode::SERVICE_UNAVAILABLE,
    "IDEMPOTENCY_STORE_UNAVAILABLE",
    "idempotency store unavailable",
);

pub(super) struct Reclaim {
    scope: String,
    key_hash: String,
}

impl Reclaim {
    pub(super) async fn finish(
        &self,
        db: &mut sqlx::SqliteConnection,
        outcome: &Value,
        ttl: i64,
    ) -> Result<()> {
        let changed = sqlx::query("UPDATE legacy_account_import_receipts SET status='succeeded',locked_us=NULL,outcome=?,expires_us=?
            WHERE scope=? AND key_hash=? AND status='failed_retryable'")
            .bind(outcome.to_string()).bind(super::receipt_expiry(ttl).saturating_mul(1_000_000)).bind(&self.scope).bind(&self.key_hash)
            .execute(db).await?.rows_affected();
        if changed != 1 {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

impl ImportTransaction<'_> {
    pub(in crate::accounts) async fn replay_legacy(
        &mut self,
        key: Option<&str>,
        raw: &str,
    ) -> Result<Option<Value>> {
        let Some(key) = key else { return Ok(None) };
        let actor = self.go_actor.as_str();
        let scoped = actor.starts_with("admin-key:");
        let scope = if scoped {
            crate::auth::scoped::legacy_receipt_namespace(Store::LEGACY_ACCOUNT_IMPORT_SCOPE, actor)
        } else {
            Store::LEGACY_ACCOUNT_IMPORT_SCOPE.to_owned()
        };
        let hash = hex::encode(Sha256::digest(key.trim().as_bytes()));
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let mut row = sqlx::query_as::<_, Receipt>(
            "SELECT fingerprint,status,locked_us,outcome
            FROM legacy_account_import_receipts WHERE scope=? AND key_hash=? AND expires_us>?",
        )
        .bind(&scope)
        .bind(&hash)
        .bind(now)
        .fetch_optional(&mut *self.db)
        .await?;
        if scoped && row.is_none() {
            // Candidates predating 0389 retained scoped fingerprints but no import response.
            row = sqlx::query_as(
                "SELECT fingerprint,'unavailable' AS status,NULL AS locked_us,NULL AS outcome
                FROM legacy_scoped_admin_receipts WHERE scope=? AND key_hash=? AND expires_us>?",
            )
            .bind(&scope)
            .bind(&hash)
            .bind(now)
            .fetch_optional(&mut *self.db)
            .await?;
        }
        let Some(row) = row else { return Ok(None) };
        if self.input.migration_origin.is_some() || self.input.confirm_existing_credentials {
            return Err(Error::Conflict);
        }
        let source =
            source_request(raw, self.input.skip_default_group_bind).ok_or(Error::Conflict)?;
        if fingerprint(actor, &source).as_deref() != Some(&row.fingerprint) {
            return Err(Error::Conflict);
        }
        let retry = row
            .locked_us
            .map(|until| (until.saturating_sub(now) / 1_000_000).max(1));
        match row.status.as_str() {
            "succeeded" => {
                let value: Value = serde_json::from_str(row.outcome.as_deref().ok_or(UNAVAILABLE)?)
                    .map_err(|_| UNAVAILABLE)?;
                if !value.as_object().ok_or(UNAVAILABLE)?.is_empty() {
                    let outcome = Outcome::deserialize(&value).map_err(|_| UNAVAILABLE)?;
                    let expected = (source.data.proxies.len(), source.data.accounts.len());
                    if receipt_totals(&outcome) != Some(expected) {
                        return Err(UNAVAILABLE);
                    }
                }
                Ok(Some(value))
            }
            "processing" => Err(Error::ImportInProgress(retry)),
            "failed_retryable" if row.locked_us.is_some_and(|t| t > now) => {
                Err(Error::Backoff(retry.unwrap_or(1)))
            }
            "failed_retryable" => {
                // Reclaim using the same decoded values used by the Go fingerprint.
                self.input.data = serde_json::from_value(
                    serde_json::to_value(source.data).map_err(|_| UNAVAILABLE)?,
                )
                .map_err(|_| UNAVAILABLE)?;
                self.reclaim = Some(Reclaim {
                    scope,
                    key_hash: hash,
                });
                Ok(None)
            }
            _ => Err(UNAVAILABLE),
        }
    }
}
