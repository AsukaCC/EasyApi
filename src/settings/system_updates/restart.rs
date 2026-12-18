use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

#[cfg(feature = "legacy-postgres")]
const SCOPE: &str = "admin.system.restart";
const MESSAGE: &str = "Service restart initiated";
fn hash(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))
}
use crate::auth::scoped::legacy_receipt_namespace as namespace;
pub(super) fn unavailable() -> Response {
    proxies::Error::ProxyFailure(
        StatusCode::SERVICE_UNAVAILABLE,
        "IDEMPOTENCY_STORE_UNAVAILABLE",
        "idempotency store unavailable",
    )
    .into_response()
}

pub(super) struct Request {
    pub(super) op: String,
    pub(super) scope: String,
    pub(super) key_hash: String,
    pub(super) fingerprint: String,
    scoped: bool,
}

impl Request {
    pub(super) async fn new(
        db: &mut SqliteConnection,
        who: &AdminCredential,
        key: &str,
        action: &super::Action,
    ) -> Result<Self, Response> {
        let scope_name = action.scope();
        let route = action.route();
        let operation = action.operation();
        let (owner, actor, scope) = match who {
            AdminCredential::Key(credential) => {
                let (id, policy) = credential
                    .verified_policy(db)
                    .await
                    .map_err(IntoResponse::into_response)?;
                ScopedPermission::FullAccess
                    .authorize_policy(&policy)
                    .map_err(IntoResponse::into_response)?;
                let actor = credential
                    .receipt_scope(&policy)
                    .map_err(IntoResponse::into_response)?;
                let scope = namespace(scope_name, &actor);
                (id, actor, scope)
            }
            _ => {
                let id = who
                    .actor_on(db, ScopedPermission::FullAccess)
                    .await
                    .map_err(IntoResponse::into_response)?;
                let actor = format!("admin:{id}");
                (id, actor, scope_name.to_owned())
            }
        };
        if !crate::admin_compliance::accepted_on(db, &owner)
            .await
            .map_err(|_| unavailable())?
        {
            return Err(crate::admin_compliance::locked());
        }
        let op = if key.is_empty() {
            let ns = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| unavailable())?
                .as_nanos();
            format!(
                "sysop-{operation}-{}",
                bigdecimal::num_bigint::BigUint::from(ns).to_str_radix(36)
            )
        } else {
            let id = hash(&format!("{operation}|admin:{owner}|{route}|{key}"));
            format!("sysop-{}", &id[..24])
        };
        let mut payload = json!({"operation_id":op});
        if let super::Action::Rollback(version) = action {
            payload["version"] = version.clone().into();
        }
        // The legacy coordinator hashes Go json.Marshal output for the version string.
        let payload = payload
            .to_string()
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        let fingerprint = hash(&format!("POST\n{route}\n{actor}\n{payload}"));
        Ok(Self {
            op,
            scope,
            key_hash: hash(key),
            fingerprint,
            scoped: matches!(who, AdminCredential::Key(_)),
        })
    }

    pub(super) async fn replay(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        now: i64,
        action: &super::Action,
    ) -> Result<Option<serde_json::Value>, Response> {
        let conflict = || {
            proxies::Error::ProxyFailure(
                StatusCode::CONFLICT,
                "IDEMPOTENCY_KEY_CONFLICT",
                "idempotency key reused with different payload",
            )
            .into_response()
        };
        #[derive(sqlx::FromRow)]
        struct Prior {
            fingerprint: String,
            status: String,
            operation_id: Option<String>,
            locked_us: Option<i64>,
            envelope: Option<Vec<u8>>,
        }
        let query = match action {
            super::Action::Restart => {
                "SELECT fingerprint,status,operation_id,locked_us,NULL AS envelope FROM system_restart_receipts WHERE scope=? AND key_hash=? AND expires_us>?"
            }
            _ => {
                "SELECT fingerprint,status,NULL AS operation_id,locked_us,envelope FROM system_install_receipts WHERE scope=? AND key_hash=? AND expires_us>?"
            }
        };
        let prior: Option<Prior> = sqlx::query_as(query)
            .bind(&self.scope)
            .bind(&self.key_hash)
            .bind(now)
            .fetch_optional(&mut *db)
            .await
            .map_err(|_| unavailable())?;
        let Some(prior) = prior else {
            if self.scoped {
                let reserved: Option<String> = sqlx::query_scalar("SELECT fingerprint FROM legacy_scoped_admin_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
                    .bind(&self.scope).bind(&self.key_hash).bind(now).fetch_optional(db).await.map_err(|_| unavailable())?;
                if let Some(old) = reserved {
                    return Err(if old == self.fingerprint {
                        unavailable()
                    } else {
                        conflict()
                    });
                }
            }
            return Ok(None);
        };
        if prior.fingerprint != self.fingerprint {
            return Err(conflict());
        }
        let remaining = (prior.locked_us.unwrap_or(now).saturating_sub(now) / 1_000_000).max(1);
        match prior.status.as_str() {
            "succeeded"
                if matches!(action, super::Action::Restart)
                    && prior.operation_id.as_deref() == Some(&self.op) =>
            {
                Ok(Some(json!({"operation_id":self.op,"message":MESSAGE})))
            }
            "succeeded" if !matches!(action, super::Action::Restart) => {
                let data = store
                    .archive_open(
                        &self.aad(),
                        prior.envelope.as_deref().ok_or_else(unavailable)?,
                    )
                    .map_err(|_| unavailable())?;
                let value: serde_json::Value =
                    serde_json::from_slice(&data).map_err(|_| unavailable())?;
                if value["operation_id"] != self.op
                    || matches!(action, super::Action::Rollback(v) if value["version"].as_str()!=Some(v.as_str()))
                {
                    return Err(unavailable());
                }
                Ok(Some(value))
            }
            "processing" if prior.locked_us.is_none() => Err(proxies::Error::ProxyFailure(
                StatusCode::CONFLICT,
                "IDEMPOTENCY_IN_PROGRESS",
                "idempotent request is still processing",
            )
            .into_response()),
            "processing" => Err(retry(
                "IDEMPOTENCY_IN_PROGRESS",
                "idempotent request is still processing",
                remaining,
                None,
            )),
            "failed_retryable" if prior.locked_us.is_some_and(|t| t > now) => {
                Err(proxies::Error::Backoff(remaining).into_response())
            }
            "failed_retryable" => Ok(None),
            _ => Err(unavailable()),
        }
    }

    pub(super) fn aad(&self) -> String {
        format!(
            "system-install:{}:{}:{}",
            self.scope, self.key_hash, self.fingerprint
        )
    }

    async fn record(
        &self,
        db: &mut SqliteConnection,
        succeeded: bool,
        retry_at: i64,
        expires: i64,
    ) -> Result<(), Response> {
        sqlx::query("INSERT INTO system_restart_receipts(scope,key_hash,fingerprint,status,operation_id,locked_us,expires_us)
            VALUES(?,?,?,?,?,?,?) ON CONFLICT(scope,key_hash) DO UPDATE SET fingerprint=excluded.fingerprint,
            status=excluded.status,operation_id=excluded.operation_id,locked_us=excluded.locked_us,expires_us=excluded.expires_us")
            .bind(&self.scope).bind(&self.key_hash).bind(&self.fingerprint).bind(if succeeded {"succeeded"} else {"failed_retryable"})
            .bind(succeeded.then_some(&self.op)).bind((!succeeded).then_some(retry_at)).bind(expires).execute(db).await.map_err(|_|unavailable())?;
        Ok(())
    }
    fn success(&self, replayed: bool) -> Response {
        let mut res =
            super::super::ok(json!({"message":MESSAGE,"operation_id":self.op})).into_response();
        if replayed {
            res.headers_mut()
                .insert("x-idempotency-replayed", "true".parse().unwrap());
        }
        res
    }
}

pub(super) fn retry(
    reason: &str,
    message: &str,
    seconds: i64,
    operation: Option<&str>,
) -> Response {
    let mut metadata = json!({"retry_after":seconds.to_string()});
    if let Some(op) = operation {
        metadata["operation_id"] = op.into();
    }
    (
        StatusCode::CONFLICT,
        [(header::RETRY_AFTER, seconds.to_string())],
        Json(json!({"code":409,"reason":reason,"message":message,"metadata":metadata})),
    )
        .into_response()
}

pub(super) async fn handle(
    State(store): State<Store>,
    who: AdminCredential,
    headers: HeaderMap,
) -> Response {
    schedule(&store, &who, &headers)
        .await
        .unwrap_or_else(|error| error)
}

async fn schedule(
    store: &Store,
    who: &AdminCredential,
    headers: &HeaderMap,
) -> Result<Response, Response> {
    let key = proxies::create_key(headers).map_err(IntoResponse::into_response)?;
    if key.is_empty() && !store.8.idempotency.observe_only {
        return Err(proxies::Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "IDEMPOTENCY_KEY_REQUIRED",
            "idempotency key is required",
        )
        .into_response());
    }
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| unavailable())?;
    let request = Request::new(&mut tx, who, key, &super::Action::Restart).await?;
    let now = super::cache::now_us();
    let missing:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM system_install_switch) OR EXISTS(SELECT 1 FROM legacy_usage_manifest h WHERE NOT EXISTS(SELECT 1 FROM legacy_restart_manifest r WHERE r.source_id=h.source_id))")
        .fetch_one(&mut *tx).await.map_err(|_|unavailable())?;
    if missing {
        return Err(unavailable());
    }
    if !key.is_empty()
        && request
            .replay(store, &mut tx, now, &super::Action::Restart)
            .await?
            .is_some()
    {
        return Ok(request.success(true));
    }
    sqlx::query("DELETE FROM system_restart_receipts WHERE expires_us<=?")
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|_| unavailable())?;
    let lock: Option<(String, i64)> = sqlx::query_as(
        "SELECT lock_owner,locked_us FROM system_operation_state WHERE singleton=1 AND locked_us>?",
    )
    .bind(now)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| unavailable())?;
    let success = lock.is_none();
    if success {
        let updated=sqlx::query("UPDATE system_operation_state SET restart_generation=restart_generation+1,lock_owner=NULL,locked_us=NULL WHERE singleton=1")
            .execute(&mut *tx).await.map_err(|_|unavailable())?;
        if updated.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    if !key.is_empty() {
        let after = |seconds: i64| now.saturating_add(seconds.saturating_mul(1_000_000));
        request
            .record(
                &mut tx,
                success,
                after(store.8.idempotency.failed_retry_backoff_seconds),
                after(store.8.idempotency.system_operation_ttl_seconds),
            )
            .await?;
    }
    tx.commit().await.map_err(|_| unavailable())?;
    if let Some((owner, end)) = lock {
        return Err(retry(
            "SYSTEM_OPERATION_BUSY",
            "another system operation is in progress",
            ((end - now) / 1_000_000).max(1),
            (!owner.is_empty()).then_some(owner.as_str()),
        ));
    }
    Ok(request.success(false))
}

impl Store {
    pub async fn restart_generation(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT restart_generation FROM system_operation_state WHERE singleton=1",
        )
        .fetch_one(&self.0)
        .await
    }
    #[cfg(feature = "legacy-postgres")]
    pub fn legacy_restart_namespace(id: &str, raw: &str) -> anyhow::Result<String> {
        Self::legacy_system_namespace(SCOPE, id, raw)
    }
    #[cfg(feature = "legacy-postgres")]
    pub fn legacy_system_namespace(scope: &str, id: &str, raw: &str) -> anyhow::Result<String> {
        let policy = serde_json::from_str(raw)?;
        Ok(namespace(
            scope,
            &crate::auth::scoped::receipt_actor_scope(id, &policy)
                .map_err(|_| anyhow::anyhow!("invalid system operation policy"))?,
        ))
    }
}
