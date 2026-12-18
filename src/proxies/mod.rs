mod archive;
mod migration;
pub(crate) use migration::{Route as MigrationRoute, SourceBackup};
mod batch_create;
mod create;
pub(crate) use create::{Creation, Receipt, create_once_on, key as create_key};
mod crypto;
#[cfg(feature = "legacy-postgres")]
pub(crate) use {
    crypto::identity as migration_proxy_identity, crypto::probe_endpoint as migration_endpoint_tag,
    dto::Proxy as MigrationProxy,
};

pub(crate) async fn migration_proxy_tag(
    db: &mut sqlx::SqliteConnection,
    keys: &crate::auth::keys::Keys,
    id: &str,
) -> Result<Vec<u8>> {
    let (proxy, _, _) = repo::load(db, id).await?.into_edit_fields(keys)?;
    Ok(crypto::probe_endpoint(keys, &proxy))
}
mod dto;
mod edit;
mod export;
mod forward;
pub(crate) use forward::ForwardProxy;
mod latency;
mod probe;
mod quality;
mod read;
mod repo;
pub(crate) use archive::database_uuid;
pub(crate) use dto::{
    ACCOUNT_FIELDS, BackupAccount, BackupProxy, Bundle, Outcome, PROXY_FIELDS, Proxy,
    fold_backup_fields, null_default,
};
pub(crate) use export::{
    authorize_backup, guard as require_admin_step_up, guard_machine_step_up,
    selected as export_proxies,
};
pub(crate) use latency::ImportProbes;
pub(crate) use probe::public_destination;
pub(crate) use repo::{admin, authorize_write, import_rows, require_acknowledgement, resolve_ref};

async fn oauth_proxy(
    db: &mut sqlx::SqliteConnection,
    keys: &crate::auth::keys::Keys,
    raw: &str,
) -> Result<Option<dto::Proxy>> {
    let Some(id) = database_uuid(raw) else {
        return Ok(None);
    };
    let row = match repo::load(db, &id.to_string()).await {
        Ok(row) => row,
        Err(Error::ProxyFailure(StatusCode::NOT_FOUND, _, _)) => return Ok(None),
        Err(error) => return Err(error),
    };
    let (proxy, _, _) = row.into_edit_fields(keys)?;
    Ok(Some(proxy))
}

pub(crate) async fn oauth_proxy_url(
    db: &mut sqlx::SqliteConnection,
    keys: &crate::auth::keys::Keys,
    raw: &str,
) -> Result<Option<reqwest::Url>> {
    oauth_proxy(db, keys, raw)
        .await?
        .map(|proxy| probe::proxy_url(&proxy).ok_or(Error::Storage))
        .transpose()
}

pub(crate) async fn active_oauth_proxy_url(
    db: &mut sqlx::SqliteConnection,
    keys: &crate::auth::keys::Keys,
    raw: &str,
) -> Result<reqwest::Url> {
    const UNAVAILABLE: Error = Error::Bad("代理不可用");
    let proxy = oauth_proxy(db, keys, raw)
        .await
        .map_err(|_| UNAVAILABLE)?
        .ok_or(UNAVAILABLE)?;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    if proxy.status != "active" || proxy.expires_at.is_some_and(|end| end <= now) {
        return Err(UNAVAILABLE);
    }
    probe::proxy_url(&proxy).ok_or(UNAVAILABLE)
}

// Capture the HTTPS client configuration and the identity checked on writeback in one snapshot.
pub(crate) async fn privacy_client_on(
    db: &mut sqlx::SqliteConnection,
    keys: &crate::auth::keys::Keys,
    id: Option<&str>,
) -> Result<(Option<Vec<u8>>, Option<reqwest::ClientBuilder>)> {
    let Some(id) = id else {
        return Ok((
            None,
            Some(
                reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none()),
            ),
        ));
    };
    let Some(proxy) = oauth_proxy(db, keys, id).await? else {
        return Ok((None, None));
    };
    Ok((
        Some(crypto::probe_endpoint(keys, &proxy)),
        probe::client_builder(&proxy),
    ))
}

pub(crate) async fn account_client(
    store: &Store,
    id: Option<&str>,
) -> Option<reqwest::ClientBuilder> {
    let Some(id) = id else {
        return Some(
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none()),
        );
    };
    let mut db = store.0.acquire().await.ok()?;
    let row = repo::load(&mut db, id).await.ok()?;
    let (proxy, _, _) = row.into_edit_fields(&store.1).ok()?;
    probe::client_builder(&proxy)
}

use crate::{Store, auth::Admin};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, Path, Query, State,
        rejection::{BytesRejection, JsonRejection},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use dto::{Import, ListQuery};
use serde_json::{Value, json};

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/admin/proxies", get(read::list).post(create_proxy))
        .route("/api/v1/admin/proxies/all", get(read::list))
        .route(
            "/api/v1/admin/proxies/{id}",
            get(read::detail).put(update).delete(remove),
        )
        .route("/api/v1/admin/proxies/batch", post(batch_create))
        .route("/api/v1/admin/proxies/batch-delete", post(batch_delete))
        .route("/api/v1/admin/proxies/{id}/test", post(test_connection))
        .route(
            "/api/v1/admin/proxies/{id}/quality-check",
            post(quality_check),
        )
        .route("/api/v1/admin/proxies/{id}/stats", get(stats))
        .route("/api/v1/admin/proxies/{id}/accounts", get(linked_accounts))
        .route("/api/v1/admin/proxies/data", get(backup).post(import))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .with_state(store)
}
pub(crate) fn username(keys: &crate::auth::keys::Keys, id: &str, auth: &[u8]) -> Result<String> {
    Ok(crypto::open(keys, id, auth)?.0)
}
#[derive(Clone)]
pub(crate) enum Error {
    Authorization(crate::auth::Error),
    Bad(&'static str),
    Crs(&'static str, &'static str),
    JsonBinding(String),
    CodexImportFormat(String),
    Denied,
    Storage,
    AccountNotFound,
    RateSyncBulkConflict(usize),
    BulkOpenAITarget(String, &'static str),
    BulkShadowProxy(String),
    BulkShadowCredentials(String),
    OpenCodeRefreshLimited(i64),
    OllamaRefreshLimited(i64),
    GrokBillingParts(u16, u16),
    GrokBillingAttempt { version: String, cause: Box<Error> },
    GrokQuotaProbeRejected(u16),
    ClaudeResetHttp(u16),
    ClaudeUsageHttp(u16),
    GeminiTier(String),
    OpenCodeRules(String),
    OpenCodeStoredRules(String),
    ProxyFailure(StatusCode, &'static str, &'static str),
    TooLarge,
    Conflict,
    Backoff(i64),
    ImportInProgress(Option<i64>),
    StepUpRequired,
    MachineStepUp,
    TotpRequired,
    BundleTooLarge,
}
pub(crate) const MIGRATION_PROXY_CONFLICT: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_PROXY_CONFLICT",
    "Proxy configuration could not be restored from the migration backup",
);
type Result<T> = std::result::Result<T, Error>;
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}
impl Error {
    pub(crate) fn grok_probe_message(code: u16) -> String {
        format!("upstream returned {code} for probe model \"grok-4.5\"")
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (s, m) = match self {
            Self::GrokBillingAttempt { cause,.. }=>return (*cause).into_response(),
            Self::GeminiTier(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
            Self::ClaudeUsageHttp(code) => return (StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"code":500,"reason":"UPSTREAM_ERROR","message":format!("API returned status {code}")}))).into_response(),
            Self::ClaudeResetHttp(code) => return (StatusCode::BAD_GATEWAY,Json(json!({"code":502,"reason":"CLAUDE_RESET_QUERY_FAILED","message":format!("reset status upstream HTTP {code}")}))).into_response(),
            Self::GrokQuotaProbeRejected(code) => {
                let status=match code {401=>StatusCode::UNAUTHORIZED,403=>StatusCode::FORBIDDEN,_=>StatusCode::BAD_GATEWAY};
                return (status,Json(json!({"code":status.as_u16(),"reason":"GROK_QUOTA_PROBE_UPSTREAM_ERROR","message":Self::grok_probe_message(code)}))).into_response();
            }
            Self::GrokBillingParts(weekly,monthly) => return (StatusCode::BAD_GATEWAY,Json(json!({
                "code":502,"reason":"GROK_QUOTA_PROBE_PARTS_FAILED","message":"weekly and monthly billing probes failed differently",
                "metadata":{"weekly_status":weekly.to_string(),"monthly_status":monthly.to_string()}
            }))).into_response(),
            Self::Crs(action, message) => return (StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"code":500,"message":format!("CRS {action} failed: {message}")}))).into_response(),
            Self::Bad(m) => (StatusCode::BAD_REQUEST, m),
            Self::ProxyFailure(status,"",msg) => (status,msg),
            Self::ProxyFailure(status,reason,msg) => return (status, Json(json!({"code":status.as_u16(),"message":msg,"reason":reason}))).into_response(),
            Self::CodexImportFormat(message) => return (StatusCode::BAD_REQUEST, Json(json!({"code":400,"message":message}))).into_response(),
            Self::JsonBinding(detail) => return (
                StatusCode::BAD_REQUEST,
                Json(json!({"code":400,"message":format!("Invalid request: {detail}")})),
            ).into_response(),
            Self::BulkOpenAITarget(id,why) => return (StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"OPENAI_BULK_TARGET_INVALID","message":format!("account {id}: {why}"),"metadata":{"account_id":id}}))).into_response(),
            Self::BulkShadowProxy(id) => return (StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"SPARK_SHADOW_PROXY_INHERITED","message":format!("spark shadow account {id} proxy is inherited from its parent and cannot be set in bulk; manage it on the parent account")}))).into_response(),
            Self::BulkShadowCredentials(id) => return (StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"SPARK_SHADOW_NO_CREDENTIALS","message":format!("spark shadow account {id} cannot hold credentials; manage credentials on the parent account")}))).into_response(),
            Self::OpenCodeRefreshLimited(seconds) => return (StatusCode::TOO_MANY_REQUESTS,Json(json!({"code":429,"reason":"OPENCODE_GO_USAGE_REFRESH_RATE_LIMITED","message":"OpenCode Go usage can be refreshed manually once every 30 seconds","metadata":{"retry_after_seconds":seconds.to_string()}}))).into_response(),
            Self::OllamaRefreshLimited(seconds) => return (StatusCode::TOO_MANY_REQUESTS,Json(json!({"code":429,"reason":"OLLAMA_CLOUD_USAGE_REFRESH_RATE_LIMITED","message":"Ollama Cloud usage can be refreshed manually once every 30 seconds","metadata":{"retry_after_seconds":seconds.to_string()}}))).into_response(),
            Self::OpenCodeRules(message) => return (StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"INVALID_OPENCODE_GO_PROTOCOL_RULES","message":message}))).into_response(),
            Self::OpenCodeStoredRules(message) => return (StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"INVALID_OPENCODE_CREDENTIALS","message":message}))).into_response(),
            Self::RateSyncBulkConflict(count) => return (
                StatusCode::CONFLICT,
                Json(json!({"code":409,"reason":"UPSTREAM_BILLING_RATE_SYNC_BULK_CONFLICT",
                    "message":"account rate multiplier cannot be changed in bulk while upstream billing rate sync is enabled",
                    "metadata":{"count":count.to_string()}})),
            ).into_response(),
            Self::ImportInProgress(retry) => {
                let mut body = json!({"code":409,"reason":"IDEMPOTENCY_IN_PROGRESS","message":"idempotent request is still processing"});
                let mut headers = header::HeaderMap::new();
                if let Some(seconds) = retry {
                    headers.insert(header::RETRY_AFTER, seconds.into());
                    body["metadata"] = json!({"retry_after":seconds.to_string()});
                }
                return (StatusCode::CONFLICT, headers, Json(body)).into_response();
            }
            Self::Backoff(seconds) => return (StatusCode::CONFLICT,[(header::RETRY_AFTER, seconds.to_string())],Json(json!({"code":409,"reason":"IDEMPOTENCY_RETRY_BACKOFF","message":"idempotent request is in retry backoff window","metadata":{"retry_after":seconds.to_string()}}))).into_response(),
            Self::Denied => (StatusCode::FORBIDDEN, "Admin access required"),
            Self::Storage => (StatusCode::SERVICE_UNAVAILABLE, "Account or proxy storage unavailable"),
            Self::AccountNotFound => return (StatusCode::NOT_FOUND,Json(json!({"code":404,"reason":"ACCOUNT_NOT_FOUND","message":"account not found"}))).into_response(),
            Self::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "Import exceeds size limit"),
            Self::BundleTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "Export exceeds import limits; narrow the selection"),
            Self::Authorization(error) => return error.into_response(),
            Self::MachineStepUp => return crate::auth::Error::MachineStepUp.into_response(),
            Self::StepUpRequired | Self::TotpRequired => {
                let (code,msg)=if matches!(self,Self::StepUpRequired){("STEP_UP_REQUIRED","This operation requires recent two-factor verification")}else{("STEP_UP_TOTP_NOT_ENABLED","Enable TOTP before performing this operation")};
                return (StatusCode::FORBIDDEN,Json(json!({"code":code,"message":msg}))).into_response();
            }
            Self::Conflict => return (StatusCode::CONFLICT,Json(json!({"code":409,"reason":"IDEMPOTENCY_KEY_CONFLICT","message":"Idempotency key reused with different payload"}))).into_response(),
        };
        (s, Json(json!({"code":s.as_u16(),"message":m}))).into_response()
    }
}
pub(crate) fn success(value: Value) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"code":0,"message":"success","data":value})),
    )
        .into_response()
}
async fn backup(
    State(store): State<Store>,
    actor: crate::auth::scoped::AdminCredential,
    Query(pairs): Query<Vec<(String, String)>>,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    authorize_backup(&mut tx, &actor).await?;
    let data = export::read(&store, &mut tx, &pairs).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(data))
}
async fn import(
    State(db): State<Store>,
    actor: crate::auth::scoped::AdminCredential,
    body: std::result::Result<Json<Import>, JsonRejection>,
) -> axum::response::Result<Response> {
    let data = body
        .map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                Error::TooLarge
            } else {
                Error::Bad("Invalid import request")
            }
        })?
        .0
        .data;
    data.check()?;
    Ok(success(json!(
        repo::import(
            &db,
            &actor,
            data.proxies.into_iter().map(|row| row.current).collect()
        )
        .await?
    )))
}
fn proxy_id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::Bad("Invalid proxy ID"))
}

async fn update(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
    body: std::result::Result<Json<Option<edit::Edit>>, JsonRejection>,
) -> Result<Response> {
    let id = proxy_id(&raw)?;
    let patch = body
        .map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                Error::ProxyFailure(
                    e.status(),
                    "REQUEST_TOO_LARGE",
                    "Request exceeds size limit",
                )
            } else {
                Error::Bad("Invalid request")
            }
        })?
        .0
        .unwrap_or_default();
    patch.validate(&id)?;
    Ok(success(edit::save(&store, &who, &id, patch).await?))
}

async fn remove(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        archive::single(&store, &who, &proxy_id(&raw)?).await?,
    ))
}

async fn create_proxy(
    State(store): State<Store>,
    Admin(who): Admin,
    headers: axum::http::HeaderMap,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let fields = create::Request::parse(&body_bytes(body)?)?;
    let key = create::key(&headers)?;
    let (data, replayed) = create::save(&store, &who, fields, key).await?;
    let mut reply = success(data);
    if replayed {
        reply.headers_mut().insert(
            "x-idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    Ok(reply)
}

pub(crate) fn body_bytes(body: std::result::Result<Bytes, BytesRejection>) -> Result<Bytes> {
    body.map_err(|err| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Error::ProxyFailure(
                err.status(),
                "REQUEST_TOO_LARGE",
                "Request exceeds size limit",
            )
        } else {
            Error::Bad("Invalid request")
        }
    })
}

async fn batch_create(
    State(store): State<Store>,
    Admin(who): Admin,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let rows = batch_create::parse(&body_bytes(body)?)?;
    Ok(success(batch_create::save(&store, &who, rows).await?))
}

async fn batch_delete(
    State(store): State<Store>,
    Admin(who): Admin,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let bytes = body_bytes(body)?;
    let ids = archive::parse_ids(&bytes)?;
    Ok(success(archive::batch(&store, &who, ids).await?))
}

async fn test_connection(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        latency::manual(&store, &who, &proxy_id(&raw)?, latency::Check::Connection).await?,
    ))
}

async fn quality_check(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        latency::manual(&store, &who, &proxy_id(&raw)?, latency::Check::Quality).await?,
    ))
}

async fn stats(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(repo::stats(&store, &who, &proxy_id(&raw)?).await?))
}

async fn linked_accounts(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = proxy_id(&raw)?;
    Ok(success(
        crate::accounts::linked_to_proxy(&store, &who, &id).await?,
    ))
}
