//! The pinned coordinator fingerprints the actor, route template and original source UUID.
use super::{CopyRequest, Error, Result, Store};
use crate::{auth::scoped::legacy_receipt_namespace, proxies};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

impl Store {
    pub const LEGACY_ACCOUNT_DUPLICATE_SCOPE: &'static str = "admin.accounts.duplicate";
}

const UNAVAILABLE: Error = Error::ProxyFailure(
    StatusCode::SERVICE_UNAVAILABLE,
    "IDEMPOTENCY_STORE_UNAVAILABLE",
    "idempotency store unavailable",
);

fn aad(scope: &str, key: &str, fingerprint: &str) -> String {
    format!("account-duplicate/v1/{scope}/{key}/{fingerprint}")
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn account_duplicate_confirmation(raw: &str) -> Option<String> {
        if raw.trim().is_empty() {
            return Some("{}".into());
        }
        let mut snapshot: Value = serde_json::from_str(raw).ok()?;
        if snapshot == json!({}) {
            return Some("{}".into());
        }
        uuid::Uuid::parse_str(snapshot["id"].as_str()?).ok()?;
        if !snapshot["name"].is_string()
            || !snapshot["platform"].is_string()
            || !snapshot["schedulable"].is_boolean()
        {
            return None;
        }
        // A stored response is already a public DTO. Mask secret-bearing fields
        // again before the snapshot is staged; keep boolean existence flags.
        fn scrub(value: &mut Value) {
            match value {
                Value::Object(fields) => {
                    for (key, child) in fields {
                        if key == "credentials_status"
                            && child
                                .as_object()
                                .is_some_and(|o| o.values().all(Value::is_boolean))
                        {
                            continue;
                        }
                        let lower = key.to_ascii_lowercase();
                        let map = key == "credentials" && child.is_object();
                        if !map
                            && !child.is_null()
                            && (crate::audit::sensitive_field(key)
                                || lower.contains("header")
                                || matches!(
                                    lower.as_str(),
                                    "login_username" | "sso" | "sso-rw" | "proxy_url"
                                ))
                            && !child.is_boolean()
                        {
                            *child = "***".into();
                        } else {
                            scrub(child);
                        }
                    }
                }
                Value::Array(items) => items.iter_mut().for_each(scrub),
                Value::String(text)
                    if text.contains("://")
                        && reqwest::Url::parse(text)
                            .is_ok_and(|u| !u.username().is_empty() || u.password().is_some()) =>
                {
                    *text = "***".into()
                }
                _ => {}
            }
        }
        scrub(&mut snapshot);
        Some(snapshot.to_string())
    }

    pub fn seal_account_duplicate_confirmation(
        &self,
        scope: &str,
        key: &str,
        fp: &str,
        raw: &str,
    ) -> anyhow::Result<Vec<u8>> {
        let context = aad(scope, key, fp);
        let sealed = self
            .archive_seal(&context, raw.as_bytes())
            .map_err(|_| anyhow::anyhow!("cannot encrypt account copy receipt"))?;
        let saved = self
            .archive_open(&context, &sealed)
            .map_err(|_| anyhow::anyhow!("cannot verify account copy receipt"))?;
        anyhow::ensure!(
            saved.as_slice() == raw.as_bytes(),
            "account copy receipt readback differs"
        );
        Ok(sealed)
    }
}

#[derive(sqlx::FromRow)]
struct Record {
    fingerprint: String,
    status: String,
    locked_us: Option<i64>,
    expires_us: i64,
    envelope: Option<Vec<u8>>,
}

pub(super) async fn lookup(
    store: &Store,
    db: &mut SqliteConnection,
    actor: &str,
    source: &str,
    key: &str,
    scoped: bool,
) -> Result<Option<(Value, &'static str)>> {
    if key.is_empty() {
        return Ok(None);
    }
    let namespace = if scoped {
        legacy_receipt_namespace(Store::LEGACY_ACCOUNT_DUPLICATE_SCOPE, actor)
    } else {
        Store::LEGACY_ACCOUNT_DUPLICATE_SCOPE.to_owned()
    };
    let hash = hex::encode(Sha256::digest(key));
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let record:Option<Record> = sqlx::query_as("SELECT fingerprint,status,locked_us,expires_us,envelope FROM legacy_account_duplicate_receipts WHERE scope=? AND key_hash=?")
        .bind(&namespace).bind(&hash).fetch_optional(&mut *db).await?;
    let row = match record {
        Some(row) if row.expires_us > now => row,
        Some(_) => return Ok(None),
        None if scoped => {
            let prior:Option<Record> = sqlx::query_as("SELECT fingerprint,'unavailable' AS status,NULL AS locked_us,expires_us,NULL AS envelope FROM legacy_scoped_admin_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
                .bind(&namespace).bind(&hash).bind(now).fetch_optional(&mut *db).await?;
            let Some(row) = prior else { return Ok(None) };
            row
        }
        None => return Ok(None),
    };
    let old: Option<String> = sqlx::query_scalar("SELECT b.source_account_id FROM account_import_origins b JOIN legacy_account_creation_manifest m ON m.source_id=b.source_id WHERE b.account_id=?")
        .bind(source).fetch_optional(&mut *db).await?;
    let payload = json!({"account_id":old.as_deref().unwrap_or(source)});
    let fp = hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/accounts/:id/duplicate\n{actor}\n{payload}"
    )));
    if fp != row.fingerprint {
        return Err(Error::Conflict);
    }
    let retry = row
        .locked_us
        .map(|end| (end.saturating_sub(now) / 1_000_000).max(1));
    let error = match row.status.as_str() {
        "succeeded" => {
            if let Some(blob) = &row.envelope
                && let Ok(bytes) = store.archive_open(&aad(&namespace, &hash, &fp), blob)
                && let Ok(data) = serde_json::from_slice(&bytes)
            {
                return Ok(Some((data, "x-idempotency-replayed")));
            }
            UNAVAILABLE
        }
        "processing" => Error::ImportInProgress(retry),
        "failed_retryable" if row.locked_us.is_some_and(|end| end > now) => {
            return Err(Error::Backoff(retry.unwrap_or(1)));
        }
        "failed_retryable" => {
            // The native coordinator commits its receipt and this takeover together.
            sqlx::query("UPDATE legacy_account_duplicate_receipts SET status='adopted',locked_us=NULL,expires_us=(unixepoch()+?)*1000000 WHERE scope=? AND key_hash=?")
                .bind(store.8.idempotency.default_ttl_seconds).bind(&namespace).bind(&hash).execute(db).await?;
            return Ok(None);
        }
        "adopted" => {
            let request = CopyRequest::resolve(db, source.to_owned(), actor, key).await?;
            let owner = if scoped {
                actor
            } else {
                actor.strip_prefix("admin:").ok_or(UNAVAILABLE)?
            };
            let (receipt, replay) = proxies::Receipt::prepare(
                store,
                db,
                owner,
                key,
                proxies::Creation::AccountDuplicate { scoped },
                &request.source,
            )
            .await?;
            if let Some(data) = replay {
                return Ok(Some((data, "x-idempotency-replayed")));
            }
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM proxy_create_receipts WHERE key_tag=?)",
            )
            .bind(receipt.key_tag())
            .fetch_one(&mut *db)
            .await?;
            if active {
                return Ok(None);
            }
            UNAVAILABLE
        }
        _ => UNAVAILABLE,
    };
    if let Ok(request) = CopyRequest::resolve(db, source.to_owned(), actor, key).await
        && let Some(id) = request.existing_id
        && let Ok(data) = super::list::detail(db, store, &id).await
    {
        return Ok(Some((data, "x-idempotency-recovered")));
    }
    Err(error)
}
