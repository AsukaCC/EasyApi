mod anthropic_apikey;
mod archive;
pub(crate) mod availability;
mod batch_credential_field;
mod batch_ids;
mod batch_refresh;
mod batch_reset;
mod billing_probe;
mod browser_sessions;
pub(crate) mod ops_stats;
mod pool_monitor;
pub(crate) use billing_probe::ProbeFlights;
pub use billing_probe::run_billing_probes;
#[cfg(test)]
mod antigravity_usage;
mod bulk_credentials;
mod bulk_groups;
mod bulk_metadata;
mod bulk_openai;
mod bulk_rate;
mod bulk_update;
pub(crate) mod capacity;
#[cfg(feature = "legacy-postgres")]
mod claude_reset;
#[cfg(test)]
mod claude_usage;
mod cloud_editor;
mod cn_protocol;
#[cfg(test)]
mod usage_cache;
pub(crate) use cn_protocol::is_cn_or_opencode;
pub(crate) mod codex_catalog;
mod connection_test;
pub(crate) mod cooldown;
mod create;
mod crs;
mod crypto;
pub(crate) mod dispatch;
mod dto;
mod edit;
mod export;
mod fingerprint;
mod gemini_oauth;
#[cfg(test)]
mod gemini_request;
pub(crate) mod go_json;
mod model_forwarding;
mod probe_account;
#[cfg(feature = "legacy-postgres")]
pub use model_forwarding::resolve as resolve_legacy_openai_forwarding;
pub(crate) mod model_names;
mod openai_claims;
mod openai_image_sizes;
mod openai_oauth;
mod openai_quota;
mod scheduler_outbox;
pub(crate) mod scheduling_pool;
pub(crate) use gemini_oauth::canonical_quota_tier;
pub(crate) use gemini_oauth::quota_tier as gemini_quota_tier;
pub(crate) use openai_oauth::OpenAiSessions;
pub(crate) use openai_quota::{UsageProbeTimes, openai_usage};
mod grok_editor;
mod grok_media;
pub(crate) mod grok_quota;
mod header_overrides;
mod http_destination;
mod import;
mod legacy_reasons;
mod list;
use crate::auth::scoped::{AdminCredential, ScopedPermission};
mod login_records;
mod models;
mod oauth_response;
pub(crate) use oauth_response::{bounded_json, bounded_json_with_limit};
mod oauth_expiry;
pub(crate) mod ollama;
mod opencode;
mod overages;
pub(crate) mod passive_usage;
mod pkce;
mod usage_settings;
pub(crate) mod ws_handshake;
pub(crate) use models::{
    CatalogLoads, check_destination, claude_effort_id, default_model_rows, group_catalog,
};
mod portable;
mod privacy;
mod probe_settings;
pub(crate) mod profit_control;
mod proxy_change;
mod proxy_fallback;
mod proxy_selection;
pub(crate) mod quota;
mod reauthorize;
mod recovery;
mod refresh;
mod responses_probe;
mod retired_fields;
mod schedulable;
mod scheduling_fields;
pub(crate) mod scheduling_threshold;
pub(crate) mod session_window;
mod shadow;
mod source_snapshot;
pub(crate) use retired_fields::purge_retired_fields;
pub(crate) mod stream_timeout;
pub(crate) mod subscription_deadline;
mod temp_rules;
pub(crate) use temp_rules::sanitize_provider_message;
pub(crate) mod tiers;
pub(crate) use list::linked_to_proxy;
pub(crate) use proxy_change::invalidate_proxy_probes;
pub use proxy_fallback::expire_proxies;
pub(crate) mod openai_health;
mod openai_quota_pause;
pub(crate) mod openai_ws;
mod vertex;
pub(crate) mod weekly;
pub(crate) use vertex::TokenCache as VertexTokenCache;

use crate::{
    Store,
    auth::Admin,
    proxies::{Bundle, Error, success},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use serde::Deserialize;

type Result<T> = std::result::Result<T, Error>;

async fn record_change(db: &mut sqlx::SqliteConnection, id: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO account_scheduler_events(event_type,account_id,payload,dedup_key)
        VALUES('account_changed',?1,'null','account_changed:' || ?1)
        ON CONFLICT(dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

async fn notify_bulk_change(db: &mut sqlx::SqliteConnection, ids: &[String]) -> Result<()> {
    sqlx::query(
        "INSERT INTO account_scheduler_events(event_type,payload) VALUES('account_bulk_changed',?)",
    )
    .bind(serde_json::json!({"account_ids":ids}).to_string())
    .execute(db)
    .await?;
    Ok(())
}

/// Expose client-facing names only; decrypted values stay inside the accounts module.
pub(crate) fn mapped_model_names(
    keys: &crate::auth::keys::Keys,
    id: &str,
    envelope: &[u8],
) -> Result<Vec<String>> {
    let fields = crypto::open(keys, id, envelope)?;
    let mapping = fields
        .credentials
        .get("model_mapping")
        .and_then(serde_json::Value::as_object);
    Ok(mapping
        .into_iter()
        .flatten()
        .filter(|(_, target)| target.is_string())
        .map(|(name, _)| name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect())
}

// Pass only model names to the candidate builder, never the private account fields.
pub(crate) fn billing_models(
    keys: &crate::auth::keys::Keys,
    id: &str,
    platform: &str,
    envelope: &[u8],
    mut collect: impl FnMut(Option<&str>, &str),
) -> Result<()> {
    let private = crypto::open(keys, id, envelope)?;
    if managed_platform(platform) {
        if !models::passthrough(&private) {
            for (source, target) in models::model_map(private.credentials.get("model_mapping")) {
                collect(Some(&source), &target);
            }
        }
        for (source, target) in models::model_map(private.credentials.get("model_forwarding")) {
            collect(Some(&source), &target);
        }
        for target in models::model_map(private.credentials.get("compact_model_mapping")).values() {
            collect(None, target);
        }
    }
    Ok(())
}

pub(crate) fn managed_platform(platform: &str) -> bool {
    platform == "openai"
}

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .merge(fingerprint::router())
        .route("/api/v1/admin/accounts", get(list).post(create::handle))
        .route(
            "/api/v1/admin/accounts/monitor",
            get(pool_monitor::status)
                .put(pool_monitor::configure)
                .post(pool_monitor::inspect),
        )
        .route(
            "/api/v1/admin/accounts/batch-logout",
            post(pool_monitor::logout),
        )
        .route("/api/v1/admin/accounts/{id}/archive", post(archive::single))
        .route("/api/v1/admin/accounts/batch-archive", post(archive::batch))
        .route("/api/v1/admin/accounts/archive", get(archive::list))
        .route(
            "/api/v1/admin/accounts/archive/{id}/restore",
            post(archive::restore),
        )
        .route(
            "/api/v1/admin/accounts/archive/{id}",
            get(archive::profile).delete(archive::purge),
        )
        .route(
            "/api/v1/admin/accounts/import/codex-session",
            post(create::codex::handle),
        )
        .route("/api/v1/admin/accounts/batch", post(create::batch))
        .route(
            "/api/v1/admin/accounts/batch-update-credentials",
            post(batch_credential_field::handle),
        )
        .route(
            "/api/v1/admin/accounts/upstream-billing-probe/batch",
            post(billing_probe::batch),
        )
        .route(
            "/api/v1/admin/accounts/upstream-billing-probe/settings",
            get(probe_settings::get).put(probe_settings::put),
        )
        .route(
            "/api/v1/admin/accounts/{id}/upstream-billing-probe",
            axum::routing::put(edit::toggle_probe).post(billing_probe::manual),
        )
        .route(
            "/api/v1/admin/accounts/subscription-tiers",
            get(tiers::summary).delete(invalid_id),
        )
        .route(
            "/api/v1/admin/accounts/{id}/test",
            post(connection_test::handle).layer(DefaultBodyLimit::max(17 * 1024 * 1024)),
        )
        .route("/api/v1/admin/accounts/{id}/models", get(models::read))
        .route(
            "/api/v1/admin/accounts/{id}/login-credentials",
            get(login_records::read),
        )
        .route(
            "/api/v1/admin/accounts/{id}/models/sync-upstream",
            post(models::sync),
        )
        .route(
            "/api/v1/admin/accounts/models/sync-upstream-preview",
            post(models::preview),
        )
        .route(
            "/api/v1/admin/accounts/{id}",
            get(detail).put(edit::handle).delete(archive::single),
        )
        .route(
            "/api/v1/admin/accounts/{id}/revert-proxy-fallback",
            post(revert_proxy),
        )
        .route(
            "/api/v1/admin/accounts/{id}/schedulable",
            post(set_schedulable),
        )
        .route(
            "/api/v1/admin/accounts/{id}/temp-unschedulable",
            get(temp_status).delete(clear_temp),
        )
        .route("/api/v1/admin/accounts/{id}/recover-state", post(recover))
        .route(
            "/api/v1/admin/accounts/{id}/set-privacy",
            post(privacy::manual),
        )
        .route(
            "/api/v1/admin/openai/generate-auth-url",
            post(openai_oauth::browser::start),
        )
        .route(
            "/api/v1/admin/openai/exchange-code",
            post(openai_oauth::browser::exchange),
        )
        .route(
            "/api/v1/admin/openai/create-from-oauth",
            post(create::from_oauth),
        )
        .route(
            "/api/v1/admin/openai/refresh-token",
            post(openai_oauth::refresh),
        )
        .route(
            "/api/v1/admin/openai/create-from-codex-pat",
            post(create::pat::handle),
        )
        .route(
            "/api/v1/admin/openai/accounts/{id}/referrals/refresh",
            post(openai_quota::referrals::refresh),
        )
        .route(
            "/api/v1/admin/openai/accounts/{id}/referrals/invite",
            post(openai_quota::referrals::invite),
        )
        .route(
            "/api/v1/admin/openai/accounts/{id}/reset-quota",
            post(openai_quota::reset),
        )
        .route(
            "/api/v1/admin/openai/accounts/{id}/quota",
            get(openai_quota::query),
        )
        .route(
            "/api/v1/admin/openai/accounts/{id}/quota/refresh",
            post(openai_quota::refresh),
        )
        .route("/api/v1/admin/accounts/{id}/refresh", post(refresh::handle))
        .route(
            "/api/v1/admin/openai/accounts/{id}/refresh",
            post(refresh::openai_account),
        )
        .route(
            "/api/v1/admin/accounts/{id}/apply-oauth-credentials",
            post(reauthorize::handle),
        )
        .route("/api/v1/admin/accounts/{id}/reset-quota", post(reset_quota))
        .route("/api/v1/admin/accounts/{id}/clear-error", post(clear_error))
        .route(
            "/api/v1/admin/accounts/{id}/clear-rate-limit",
            post(clear_limits),
        )
        .route(
            "/api/v1/admin/accounts/batch-clear-error",
            // Gin still resolves GET on this path through the account detail handler.
            post(batch_reset::handle).get(invalid_id).delete(invalid_id),
        )
        .route(
            "/api/v1/admin/accounts/batch-refresh",
            post(batch_refresh::handle)
                .get(invalid_id)
                .delete(invalid_id),
        )
        .route(
            "/api/v1/admin/accounts/bulk-update",
            post(bulk_update::handle).get(invalid_id).delete(invalid_id),
        )
        .route(
            "/api/v1/admin/accounts/batch-delete",
            post(archive::batch).get(invalid_id).delete(invalid_id),
        )
        .route("/api/v1/admin/accounts/sync/crs", post(crs::confirm))
        .route(
            "/api/v1/admin/accounts/sync/crs/preview",
            post(crs::preview),
        )
        .route(
            "/api/v1/admin/accounts/data",
            get(export).post(import::<false>).delete(invalid_id),
        )
        .route(
            "/api/v1/admin/accounts/data/export",
            post(export_selected),
        )
        .route(
            "/api/v1/admin/accounts/data/preflight",
            post(import::<true>),
        )
        .route(
            "/api/v1/admin/accounts/admin-usage",
            axum::routing::delete(invalid_id),
        )
        .route(
            "/api/v1/admin/accounts/profit",
            axum::routing::delete(invalid_id),
        )
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .with_state(store)
}

#[derive(Deserialize)]
struct Import<T = Bundle> {
    // Selected by the server route, never by a field in the backup.
    #[serde(skip)]
    preflight: bool,
    #[serde(default)]
    restore_linked_shadow: bool,
    data: T,
    #[serde(skip)]
    previous_proxies: Option<Vec<crate::proxies::Proxy>>,
    migration_origin: Option<import::Origin>,
    skip_default_group_bind: Option<bool>,
    #[serde(default)]
    confirm_existing_credentials: bool,
}

async fn import<const PREFLIGHT: bool>(
    State(store): State<Store>,
    actor: crate::auth::scoped::AdminCredential,
    headers: HeaderMap,
    body: std::result::Result<Json<Import<Box<serde_json::value::RawValue>>>, JsonRejection>,
) -> axum::response::Result<Response> {
    let Json(input) = body.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Error::TooLarge
        } else {
            Error::Bad("Invalid import request")
        }
    })?;
    let raw = input.data;
    let data = portable::decode(raw.get())?;
    if data.kind == portable::KIND && (input.migration_origin.is_some()
        || input.skip_default_group_bind == Some(false) || input.confirm_existing_credentials)
    {
        return Err(Error::Bad(portable::INVALID).into());
    }
    if let Some(origin) = &input.migration_origin {
        origin.verify(raw.get(), data.accounts.len())?;
    }
    if input.restore_linked_shadow && input.migration_origin.is_none() {
        return Err(Error::Bad("Linked shadow restore requires migration origin").into());
    }
    let (data, previous_proxies) = data.into_account_bundle();
    let input = Import {
        previous_proxies,
        preflight: PREFLIGHT,
        restore_linked_shadow: input.restore_linked_shadow,
        data,
        migration_origin: input.migration_origin,
        skip_default_group_bind: input.skip_default_group_bind,
        confirm_existing_credentials: input.confirm_existing_credentials,
    };
    let normalized = crate::proxies::create_key(&headers)?;
    let key = (!normalized.is_empty()).then_some(normalized);
    // Older Rust receipts hashed the exact header bytes. Retain the submitted
    // spelling for lookup on the first retry after upgrading.
    let original_key = headers.get("Idempotency-Key").and_then(|v| v.to_str().ok());
    let mut transaction = import::ImportTransaction::begin(&store, &actor, input, key).await?;
    if let (Some(original), Some(normalized)) = (original_key, key)
        && original != normalized
    {
        transaction.adopt_original_key(&store, original).await?;
    }
    let (data, replayed) = transaction.submit(&store, key, raw.get()).await?;
    let mut response = success(data);
    if replayed {
        response.headers_mut().insert(
            "x-idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    Ok(response)
}

async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
    Query(q): Query<list::Filters>,
    axum::Extension(zone): axum::Extension<chrono_tz::Tz>,
    headers: HeaderMap,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let response = if let Some(policy) =
        list::read_policy(&mut tx, &actor, ScopedPermission::AccountRead).await?
    {
        success(list::scoped::page(&mut tx, &store, q, &policy).await?)
    } else {
        list::read(&store, &mut tx, q, &headers, zone).await?
    };
    tx.commit().await.map_err(Error::from)?;
    Ok(response)
}

async fn export(
    State(store): State<Store>,
    actor: crate::auth::scoped::AdminCredential,
    Query(pairs): Query<Vec<(String, String)>>,
    Query(filters): Query<list::Filters>,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    crate::proxies::authorize_backup(&mut tx, &actor).await?;
    let data = export::read(&store, &mut tx, &pairs, filters).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(backup_response(data))
}

fn backup_response(data: serde_json::Value) -> Response {
    let mut response = success(data);
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

async fn export_selected(
    State(store): State<Store>,
    actor: AdminCredential,
    input: std::result::Result<Json<export::Selection>, JsonRejection>,
) -> axum::response::Result<Response> {
    // These downloads are interactive and never accept management keys.
    if !matches!(actor, AdminCredential::Unrestricted(crate::auth::AdminProof::Session(_))) {
        return Err(Error::MachineStepUp.into());
    }
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    crate::proxies::authorize_backup(&mut tx, &actor).await?;
    let Json(selection) = input.map_err(|_| Error::Bad("Invalid account selection"))?;
    let data = export::selected(&store, &mut tx, selection).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(backup_response(data))
}

async fn detail(
    State(store): State<Store>,
    Path(raw): Path<String>,
    axum::Extension(zone): axum::Extension<chrono_tz::Tz>,
    actor: AdminCredential,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    if let Some(policy) =
        list::read_policy(&mut tx, &actor, ScopedPermission::AccountDetail).await?
    {
        let data = list::scoped::detail(&mut tx, &store, &raw, &policy).await?;
        tx.commit().await.map_err(Error::from)?;
        return Ok(success(data));
    }
    let id = account_id(&raw)?;
    let mut info = list::detail(&mut tx, &store, &id).await?;
    crate::usage_history::attach_window_costs(&mut tx, std::slice::from_mut(&mut info), zone).await;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(info))
}

/// Full-access account operations validate the principal before binding input, then
/// revalidate the same proof in the transaction that uses or returns credentials.
#[derive(Clone)]
struct FullAdmin(AdminCredential);

impl axum::extract::FromRequestParts<Store> for FullAdmin {
    type Rejection = Error;
    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        store: &Store,
    ) -> Result<Self> {
        let actor = AdminCredential::from_request_parts(parts, store)
            .await
            .map_err(Error::Authorization)?;
        let admin = Self(actor);
        admin.owner(&mut *store.0.acquire().await?).await?;
        Ok(admin)
    }
}

impl FullAdmin {
    async fn owner(&self, db: &mut sqlx::SqliteConnection) -> Result<String> {
        self.0
            .actor_on(db, ScopedPermission::FullAccess)
            .await
            .map_err(Error::Authorization)
    }

    async fn authorize_write(&self, db: &mut sqlx::SqliteConnection) -> Result<()> {
        let owner = self.owner(db).await?;
        crate::proxies::require_acknowledgement(db, &owner).await
    }
}

async fn write_access(
    store: &Store,
    actor: &AdminCredential,
    permission: ScopedPermission,
) -> axum::response::Result<(
    sqlx::Transaction<'static, sqlx::Sqlite>,
    Option<crate::settings::ScopedKeyPolicy>,
)> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let policy = write_policy_on(&mut tx, actor, permission).await?;
    Ok((tx, policy))
}

async fn write_policy_on(
    db: &mut sqlx::SqliteConnection,
    actor: &AdminCredential,
    permission: ScopedPermission,
) -> axum::response::Result<Option<crate::settings::ScopedKeyPolicy>> {
    let (owner, policy) = actor.policy_on(db, permission).await?;
    if !crate::admin_compliance::accepted_on(db, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok(policy)
}

// An authorization failure ends the batch. A storage or account failure belongs
// to this item, so the caller can report it and continue with independent items.
async fn write_batch_item(
    store: &Store,
    actor: &AdminCredential,
    change: impl AsyncFnOnce(&mut sqlx::SqliteConnection) -> Result<()>,
) -> axum::response::Result<Result<()>> {
    let mut tx = match store.0.begin_with("BEGIN IMMEDIATE").await {
        Ok(tx) => tx,
        Err(e) => return Ok(Err(e.into())),
    };
    write_policy_on(&mut tx, actor, ScopedPermission::FullAccess).await?;
    if let Err(e) = change(&mut tx).await {
        tx.rollback().await.map_err(Error::from)?;
        return Ok(Err(e));
    }
    Ok(tx.commit().await.map_err(Error::from))
}

async fn set_schedulable(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: std::result::Result<axum::body::Bytes, axum::extract::rejection::BytesRejection>,
) -> axum::response::Result<Response> {
    let (tx, policy) = write_access(&store, &actor, ScopedPermission::AccountStatus).await?;
    let result = if let Some(policy) = policy {
        schedulable::scoped(
            &store,
            tx,
            &policy,
            &raw,
            &crate::proxies::body_bytes(body)?,
        )
        .await?
    } else {
        let id = account_id(&raw)?;
        let enabled = schedulable::decode(&crate::proxies::body_bytes(body)?)?;
        schedulable::save(&store, tx, &id, enabled).await?
    };
    Ok(success(result))
}

async fn revert_proxy(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = account_id(&raw)?;
    proxy_fallback::revert(&store, &who, &id).await?;
    Ok(success(serde_json::json!({"message":"reverted"})))
}

async fn invalid_id(_: Admin) -> Error {
    Error::Bad("Invalid account ID")
}

pub(crate) fn account_id(raw: &str) -> Result<String> {
    // The pinned google/uuid.Parse accepts 32 hex digits, the hyphenated form,
    // a case-insensitive URN prefix, or a 36-byte UUID between two wrapper bytes.
    let raw = raw.trim();
    let inner = match raw.len() {
        32 | 36 => Some(raw),
        38 => raw.get(1..37),
        45 if raw
            .get(..9)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("urn:uuid:")) =>
        {
            raw.get(9..)
        }
        _ => None,
    }
    .ok_or(Error::Bad("Invalid account ID"))?;
    uuid::Uuid::parse_str(inner)
        .map(|id| id.to_string())
        .map_err(|_| Error::Bad("Invalid account ID"))
}

async fn temp_status(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        recovery::status(&store, &who, &account_id(&raw)?).await?,
    ))
}

async fn recover(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        recovery::apply(&store, &who, &account_id(&raw)?, recovery::Action::Recover).await?,
    ))
}

async fn reset_quota(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = account_id(&raw)?;
    Ok(success(quota::reset(&store, &who, &id).await?))
}

async fn clear_limits(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        recovery::apply(
            &store,
            &who,
            &account_id(&raw)?,
            recovery::Action::ClearRateLimit,
        )
        .await?,
    ))
}

async fn clear_temp(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(success(
        recovery::apply(
            &store,
            &who,
            &account_id(&raw)?,
            recovery::Action::ClearTemp,
        )
        .await?,
    ))
}

async fn clear_error(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> axum::response::Result<Response> {
    let (mut tx, policy) = write_access(&store, &actor, ScopedPermission::AccountRecover).await?;
    let action = recovery::Action::ClearError;
    if let Some(policy) = policy {
        let (id, _) = edit::scoped::authorize_action(&mut tx, &raw, &policy, "accounts.recover")
            .await
            .map_err(edit::scoped::public_error)?;
        recovery::change_on(&mut tx, &store, &id, action)
            .await
            .map_err(edit::scoped::public_error)?;
        tx.commit()
            .await
            .map_err(Error::from)
            .map_err(edit::scoped::public_error)?;
        return Ok(success(serde_json::json!({"id":id,"status":"active"})));
    }
    let id = account_id(&raw)?;
    recovery::change_on(&mut tx, &store, &id, action).await?;
    let data = list::detail(&mut tx, &store, &id).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(data))
}

// Only in unit tests on an isolated SQLite connection, after checking the real
// 0460 view rejects the old account. Keep the pre-migration decoder assertions.
#[cfg(test)]
async fn historical_fixture(db: &mut sqlx::SqliteConnection) {
    sqlx::query(
        "CREATE TEMP VIEW managed_upstream_accounts AS SELECT * FROM main.upstream_accounts",
    )
    .execute(db)
    .await
    .unwrap();
}
