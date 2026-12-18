//! Administrator CRUD for the TLS template editor.
use super::{Error, Result, Store};
use crate::{
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Sqlite, Transaction};

mod repo;

pub(crate) const COLLECTION: &str = "/api/v1/admin/tls-fingerprint-profiles";
pub(crate) const ITEM: &str = "/api/v1/admin/tls-fingerprint-profiles/{id}";
const MISSING: Error = Error::ProxyFailure(StatusCode::NOT_FOUND, "", "Profile not found");

// Go decodes a null slice as absent, and a null scalar element as its zero value.
fn optional_slice<'de, T, D>(deserializer: D) -> std::result::Result<Option<Vec<T>>, D::Error>
where
    T: Deserialize<'de> + Default,
    D: serde::Deserializer<'de>,
{
    let input = Option::<Vec<Option<T>>>::deserialize(deserializer)?;
    Ok(input.map(|values| values.into_iter().map(Option::unwrap_or_default).collect()))
}

#[derive(Default, Deserialize, Serialize)]
struct Input {
    name: Option<String>,
    description: Option<String>,
    enable_grease: Option<bool>,
    #[serde(default, deserialize_with = "optional_slice")]
    cipher_suites: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    curves: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    point_formats: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    signature_algorithms: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    alpn_protocols: Option<Vec<String>>,
    #[serde(default, deserialize_with = "optional_slice")]
    supported_versions: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    key_share_groups: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    psk_modes: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "optional_slice")]
    extensions: Option<Vec<u16>>,
}

pub(super) fn router() -> Router<Store> {
    Router::new()
        .route(COLLECTION, get(list).post(create))
        .route(ITEM, get(detail).put(update).delete(delete))
}

async fn authorized(
    store: &Store,
    actor: &AdminCredential,
    write: bool,
) -> axum::response::Result<Transaction<'static, Sqlite>> {
    let mut tx = if write {
        store.0.begin_with("BEGIN IMMEDIATE").await
    } else {
        store.0.begin().await
    }
    .map_err(Error::from)?;
    let owner = actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if write
        && !crate::admin_compliance::accepted_on(&mut tx, &owner)
            .await
            .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok(tx)
}

fn id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::Bad("Invalid profile ID"))
}

async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
) -> axum::response::Result<Response> {
    let mut tx = authorized(&store, &actor, false).await?;
    Ok(proxies::success(json!(repo::list(&mut tx).await?)))
}

async fn detail(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> axum::response::Result<Response> {
    let mut tx = authorized(&store, &actor, false).await?;
    Ok(proxies::success(repo::get(&mut tx, &id(&raw)?).await?))
}

type Body = std::result::Result<Bytes, BytesRejection>;
async fn create(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Body,
) -> axum::response::Result<Response> {
    save(store, actor, None, body).await
}

async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: Body,
) -> axum::response::Result<Response> {
    save(store, actor, Some(raw), body).await
}

async fn save(
    store: Store,
    actor: AdminCredential,
    raw: Option<String>,
    body: Body,
) -> axum::response::Result<Response> {
    let mut tx = authorized(&store, &actor, true).await?;
    let id = raw.as_deref().map(id).transpose()?;
    let input = serde_json::from_slice::<Option<Input>>(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?
        .unwrap_or_default();
    let saved = repo::save(&mut tx, id.as_deref(), input).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(saved))
}

async fn delete(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> axum::response::Result<Response> {
    let mut tx = authorized(&store, &actor, true).await?;
    repo::delete(&mut tx, &id(&raw)?).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(
        json!({"message":"Profile deleted successfully"}),
    ))
}
