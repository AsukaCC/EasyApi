use super::{Error, Result, Store, create::Input};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

const SCOPE: &str = "admin.usage.cleanup_tasks.create";
const UNAVAILABLE: Error = Error::Http(
    503,
    "IDEMPOTENCY_STORE_UNAVAILABLE",
    "idempotency store unavailable",
);

fn namespace(actor_scope: &str, scoped: bool) -> String {
    if scoped {
        format!(
            "scoped-admin:{}",
            hex::encode(Sha256::digest(format!("{SCOPE}\0{actor_scope}")))
        )
    } else {
        SCOPE.to_owned()
    }
}
fn fingerprint(operator_id: &str, actor_scope: &str, body: &Input) -> Result<String> {
    #[derive(Serialize)]
    struct Payload<'a> {
        operator_id: &'a str,
        body: &'a Input,
    }
    // The pinned coordinator hashes Go's ordered struct JSON, including null fields.
    let payload = serde_json::to_string(&Payload { operator_id, body })
        .map_err(|_| Error::Storage)?
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/usage/cleanup-tasks\n{actor_scope}\n{payload}"
    ))))
}
fn aad(scope: &str, key: &str, fp: &str) -> String {
    format!("usage-cleanup/replay/{scope}/{key}/{fp}")
}

#[derive(sqlx::FromRow)]
struct Record {
    fingerprint: String,
    status: String,
    envelope: Option<Vec<u8>>,
    locked_us: Option<i64>,
}
pub(super) async fn lookup(
    store: &Store,
    db: &mut SqliteConnection,
    actor: &str,
    actor_scope: &str,
    scoped: bool,
    key: &str,
    body: &Input,
) -> Result<Option<Value>> {
    let proof:Option<bool>=sqlx::query_scalar("SELECT c.source_id IS h.source_id AND c.replay_records IS NOT NULL
        FROM legacy_usage_manifest h LEFT JOIN legacy_usage_cleanup_manifest c USING(singleton) WHERE h.singleton=1").fetch_optional(&mut *db).await?;
    match proof {
        None => return Ok(None),
        Some(false) => return Err(UNAVAILABLE),
        Some(true) => {}
    }
    let scope = namespace(actor_scope, scoped);
    let hash = hex::encode(Sha256::digest(key));
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let old:Option<Record>=sqlx::query_as("SELECT fingerprint,status,envelope,locked_us FROM legacy_cleanup_replays WHERE scope=? AND key_hash=? AND expires_us>?")
        .bind(&scope).bind(&hash).bind(now).fetch_optional(&mut *db).await?;
    let conflict = Error::Http(
        409,
        "IDEMPOTENCY_KEY_CONFLICT",
        "idempotency key reused with different payload",
    );
    let Some(old) = old else {
        // The policy in effect when a request ran can be restored after migration.
        // Its generic scoped receipt still carries the fingerprint, but no cleanup response.
        if scoped {
            let reserved: Option<String> = sqlx::query_scalar(
                "SELECT fingerprint FROM legacy_scoped_admin_receipts
                 WHERE scope=? AND key_hash=? AND expires_us>?",
            )
            .bind(&scope)
            .bind(&hash)
            .bind(now)
            .fetch_optional(db)
            .await?;
            if let Some(prior) = reserved {
                return Err(if prior == fingerprint(actor, actor_scope, body)? {
                    UNAVAILABLE
                } else {
                    conflict
                });
            }
        }
        return Ok(None);
    };
    if old.status == "adopted" {
        return Ok(None);
    }
    let fp = fingerprint(actor, actor_scope, body)?;
    if old.fingerprint != fp {
        return Err(conflict);
    }
    let seconds = old
        .locked_us
        .map(|until| (until.saturating_sub(now) / 1_000_000).max(1));
    match old.status.as_str() {
        "succeeded" => {
            let blob = old.envelope.ok_or(UNAVAILABLE)?;
            let raw = store
                .archive_open(&aad(&scope, &hash, &fp), &blob)
                .map_err(|_| UNAVAILABLE)?;
            Ok(Some(serde_json::from_slice(&raw).map_err(|_| UNAVAILABLE)?))
        }
        "processing" => Err(Error::CleanupProcessing(seconds)),
        "failed_retryable" if old.locked_us.is_some_and(|u| u > now) => Err(Error::Receipt(
            crate::proxies::Error::Backoff(seconds.unwrap_or(1)),
        )),
        "failed_retryable" => {
            sqlx::query(
                "UPDATE legacy_cleanup_replays SET status='adopted' WHERE scope=? AND key_hash=?",
            )
            .bind(scope)
            .bind(hash)
            .execute(db)
            .await?;
            Ok(None)
        }
        _ => Err(UNAVAILABLE),
    }
}

#[cfg(feature = "legacy-postgres")]
mod import {
    use super::*;
    use anyhow::{Result, ensure};
    use chrono::FixedOffset;
    use serde::Deserialize;
    use uuid::Uuid;

    // Validate the projection before retaining the original serialized snapshot.
    // Creation returns a pending task, even if the task has completed since then.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Confirmation {
        id: Uuid,
        created_by: Uuid,
        status: String,
        deleted_rows: i64,
        filters: Value,
        created_at: DateTime<FixedOffset>,
        updated_at: DateTime<FixedOffset>,
    }
    fn allowed(raw: &str) -> bool {
        let Ok(data) = serde_json::from_str::<Value>(raw) else {
            return false;
        };
        if data.as_object().is_some_and(|m| m.is_empty()) {
            return true;
        }
        let Ok(task) = serde_json::from_value::<Confirmation>(data) else {
            return false;
        };
        if task.id.is_nil()
            || task.created_by.is_nil()
            || task.status != "pending"
            || task.deleted_rows != 0
            || task.updated_at < task.created_at
        {
            return false;
        }
        let Some(filters) = task.filters.as_object() else {
            return false;
        };
        ["start_time", "end_time"].iter().all(|k| {
            filters
                .get(*k)
                .and_then(Value::as_str)
                .is_some_and(|s| DateTime::parse_from_rfc3339(s).is_ok())
        }) && filters.iter().all(|(k, v)| match k.as_str() {
            "start_time" | "end_time" | "user_id" | "api_key_id" | "account_id" | "group_id"
            | "model" => v.is_string(),
            "request_type" => v.as_str().is_some_and(|s| {
                matches!(
                    s,
                    "unknown" | "sync" | "stream" | "ws_v2" | "cyber" | "live" | "test"
                )
            }),
            "stream" => v.is_boolean(),
            "billing_type" => v.as_i64().is_some_and(|n| i8::try_from(n).is_ok()),
            _ => false,
        })
    }
    impl Store {
        pub const LEGACY_CLEANUP_SCOPE: &'static str = SCOPE;
        pub fn legacy_cleanup_namespace(id: &str, raw: &str) -> Result<String> {
            let policy = serde_json::from_str(raw)
                .map_err(|_| anyhow::anyhow!("invalid cleanup key policy"))?;
            let actor = crate::auth::scoped::receipt_actor_scope(id, &policy)
                .map_err(|_| anyhow::anyhow!("invalid cleanup key policy"))?;
            Ok(namespace(&actor, true))
        }
        pub fn protect_cleanup_confirmation(
            &self,
            scope: &str,
            key: &str,
            fp: &str,
            raw: &str,
        ) -> Result<Option<Vec<u8>>> {
            if !allowed(raw) {
                return Ok(None);
            }
            let aad = aad(scope, key, fp);
            let blob = self
                .archive_seal(&aad, raw.as_bytes())
                .map_err(|_| anyhow::anyhow!("cannot protect cleanup confirmation"))?;
            let read = self
                .archive_open(&aad, &blob)
                .map_err(|_| anyhow::anyhow!("cannot verify cleanup confirmation"))?;
            ensure!(
                read.as_slice() == raw.as_bytes(),
                "cleanup confirmation readback mismatch"
            );
            Ok(Some(blob))
        }
    }
}
