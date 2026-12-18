#[cfg(feature = "legacy-postgres")]
mod import;
#[cfg(feature = "legacy-postgres")]
pub(super) use import::import_config;
mod config;
mod health;
mod maintenance;
mod notice;
mod probe;
mod runtime;
pub(crate) use runtime::Runtime;
#[cfg(test)]
mod contracts;
mod gateway;
mod logs;
#[cfg(feature = "legacy-postgres")]
pub use logs::excerpt as moderation_excerpt;
mod profile;
pub(crate) use gateway::{check, policy_for};
mod input;
pub(crate) use input::Body;
pub(crate) use logs::CheckInput;
mod repo;
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies::{self, Error as Fault},
};
use axum::{
    Router,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
pub(super) use repo::enabled;

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/risk-control/config", get(read).put(update))
        .route("/api/v1/admin/risk-control/logs", get(logs::list))
        .route("/api/v1/admin/risk-control/status", get(status))
        .route(
            "/api/v1/admin/risk-control/api-keys/test",
            axum::routing::post(probe::test).layer(axum::extract::DefaultBodyLimit::max(16 << 20)),
        )
        .route(
            "/api/v1/admin/risk-control/hashes",
            axum::routing::delete(delete_hash),
        )
        .route(
            "/api/v1/admin/risk-control/hashes/all",
            axum::routing::delete(clear_hashes),
        )
        .route(
            "/api/v1/admin/risk-control/users/{user_id}/unban",
            axum::routing::post(logs::unban),
        )
}

fn invalid(reason: &'static str, message: &'static str) -> Fault {
    Fault::ProxyFailure(StatusCode::BAD_REQUEST, reason, message)
}
fn invalid_body() -> Fault {
    Fault::Bad("Invalid request: invalid content moderation configuration")
}

async fn read(State(store): State<Store>, actor: AdminCredential) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let cfg = repo::load(&store, &mut tx).await?;
    tx.commit().await?;
    Ok(proxies::success(cfg.view(&store.17.health)))
}
async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) = authorize_write(&mut tx, &actor).await {
        return Ok(response);
    }
    let patch = serde_json::from_slice(&proxies::body_bytes(body)?).map_err(|_| invalid_body())?;
    let mut cfg = repo::load(&store, &mut tx).await?;
    let proxies = cfg.update(patch)?;
    repo::validate_refs(&mut tx, &proxies, cfg.required_groups()).await?;
    repo::save(&store, &mut tx, &cfg).await?;
    tx.commit().await?;
    store.17.configure(&store, &cfg.policy);
    Ok(proxies::success(cfg.view(&store.17.health)))
}

async fn status(State(store): State<Store>, actor: AdminCredential) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let cfg = repo::load(&store, &mut tx).await?;
    let enabled = repo::enabled(&mut tx).await?;
    let count = repo::hash_count(&mut tx).await?;
    tx.commit().await?;
    let mut status = store.17.status(&cfg.policy);
    store.17.health.add_status(&cfg, &mut status);
    status["flagged_hash_count"] = count.into();
    status["risk_control_enabled"] = enabled.into();
    Ok(proxies::success(status))
}
async fn delete_hash(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    #[derive(serde::Deserialize, Default)]
    struct Input {
        input_hash: Option<String>,
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) = authorize_write(&mut tx, &actor).await {
        return Ok(response);
    }
    let parsed = serde_json::from_slice::<Option<Input>>(&proxies::body_bytes(body)?)
        .map_err(|_| Fault::Bad("Invalid request: invalid hash request"))?
        .unwrap_or_default();
    let hash = parsed
        .input_hash
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(
            "INVALID_CONTENT_MODERATION_HASH",
            "风险输入哈希无效",
        ));
    }
    let deleted = repo::delete_hashes(&mut tx, Some(&hash)).await? > 0;
    tx.commit().await?;
    Ok(proxies::success(
        serde_json::json!({"input_hash":hash,"deleted":deleted}),
    ))
}
async fn clear_hashes(
    State(store): State<Store>,
    actor: AdminCredential,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) = authorize_write(&mut tx, &actor).await {
        return Ok(response);
    }
    let count = repo::delete_hashes(&mut tx, None).await?;
    tx.commit().await?;
    Ok(proxies::success(serde_json::json!({"deleted":count})))
}
async fn authorize_write(
    db: &mut sqlx::SqliteConnection,
    actor: &AdminCredential,
) -> Result<(), Response> {
    let id = actor
        .actor_on(db, ScopedPermission::FullAccess)
        .await
        .map_err(IntoResponse::into_response)?;
    if crate::admin_compliance::accepted_on(db, &id)
        .await
        .map_err(|_| Fault::Storage.into_response())?
    {
        Ok(())
    } else {
        Err(crate::admin_compliance::locked())
    }
}
