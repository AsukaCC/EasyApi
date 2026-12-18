mod admin_groups;
mod crypto;
pub(crate) use crypto::{matches_fragment, owner_matches};
mod dto;
pub(crate) mod fingerprint;
pub(crate) mod gateway;
#[cfg(feature = "legacy-postgres")]
pub(crate) mod legacy;
mod meters;
mod repo;
use crate::{Store, auth};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/keys", get(list).post(create))
        .route("/api/v1/keys/{id}", get(one).put(update).delete(remove))
        .route("/api/v1/admin/users/{id}/api-keys", get(admin_user_keys))
        .route(
            "/api/v1/admin/users/{id}/replace-group",
            axum::routing::post(admin_groups::replace_user_group),
        )
        .route("/api/v1/admin/groups/{id}/api-keys", get(admin_group_keys))
        .route(
            "/api/v1/admin/api-keys/{id}",
            axum::routing::put(admin_groups::update),
        )
        .layer(DefaultBodyLimit::max(65536))
        .with_state(store)
}

#[cfg(feature = "legacy-postgres")]
pub(crate) fn read_router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/keys", get(list))
        .route("/api/v1/keys/{id}", get(one))
        .with_state(store)
}
pub(crate) enum Error {
    Auth(auth::Error),
    Contract(u16, &'static str, &'static str),
    Storage,
}
type Result<T> = std::result::Result<T, Error>;
impl From<auth::Error> for Error {
    fn from(e: auth::Error) -> Self {
        Self::Auth(e)
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Storage
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (code, reason, message) = match self {
            Self::Auth(e) => return e.into_response(),
            Self::Storage => (503, "", "API key storage unavailable"),
            Self::Contract(c, r, m) => (c, r, m),
        };
        let mut body = json!({"code":code,"message":message});
        if !reason.is_empty() {
            body["reason"] = json!(reason);
        }
        (StatusCode::from_u16(code).unwrap(), Json(body)).into_response()
    }
}
const MISSING: Error = Error::Contract(404, "API_KEY_NOT_FOUND", "api key not found");
const INVALID: Error = Error::Contract(400, "", "Invalid request");
fn success(data: Value) -> Response {
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"code":0,"message":"success","data":data})),
    )
        .into_response()
}
fn language(h: &HeaderMap) -> &str {
    h.get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}
fn uuid(id: &str) -> Result<String> {
    uuid::Uuid::parse_str(id.trim())
        .map(|u| u.to_string())
        .map_err(|_| Error::Contract(400, "", "Invalid key ID"))
}

async fn list(
    State(s): State<Store>,
    h: HeaderMap,
    Query(q): Query<dto::Filters>,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    Ok(success(
        repo::list(&s, &mut tx, &owner, q, language(&h), true).await?,
    ))
}
async fn admin_key_transaction<'a>(
    store: &'a Store,
    headers: &HeaderMap,
) -> Result<sqlx::Transaction<'a, sqlx::Sqlite>> {
    let claims = store.admin_claims(headers)?;
    let mut tx = store.0.begin().await?;
    let admin = Store::admin_on(&mut tx, &claims).await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &admin.id).await? {
        return Err(Error::Contract(
            423,
            "ADMIN_COMPLIANCE_ACK_REQUIRED",
            "administrator compliance acknowledgement is required",
        ));
    }
    Ok(tx)
}
async fn admin_group_keys(
    State(store): State<Store>,
    Path(raw): Path<String>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response> {
    let mut tx = admin_key_transaction(&store, &headers).await?;
    let group = uuid::Uuid::parse_str(raw.trim())
        .map_err(|_| Error::Contract(400, "", "Invalid group ID"))?
        .to_string();
    let p = crate::usage_history::ListParams::parse(query.as_deref().unwrap_or(""));
    let (page, size) = crate::usage_history::list_pagination(&p, 1000);
    Ok(success(
        repo::group_keys(&store, &mut tx, &group, page, size).await?,
    ))
}
async fn admin_user_keys(
    State(store): State<Store>,
    Path(raw): Path<String>,
    headers: HeaderMap,
    Query(query): Query<dto::Filters>,
) -> Result<Response> {
    let mut tx = admin_key_transaction(&store, &headers).await?;
    let owner = uuid::Uuid::parse_str(raw.trim())
        .map_err(|_| Error::Contract(400, "", "Invalid user ID"))?
        .to_string();
    let pagination = dto::Filters {
        page: query.page,
        page_size: query.page_size,
        limit: query.limit,
        sort_by: query.sort_by,
        sort_order: query.sort_order,
        ..Default::default()
    };
    Ok(success(
        repo::list(
            &store,
            &mut tx,
            &owner,
            pagination,
            language(&headers),
            false,
        )
        .await?,
    ))
}
async fn one(State(s): State<Store>, Path(id): Path<String>, h: HeaderMap) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    let id = uuid(&id)?;
    let mut out = repo::read(&s, &mut tx, &owner, &id, Some(language(&h))).await?;
    let counts = repo::current_counts(&s, &mut tx, &owner, std::iter::once(id.as_str())).await?;
    out["current_concurrency"] = json!(counts.get(&id).copied().unwrap_or(0));
    out["user"] = s.panel_user_on(&mut tx, &h).await?;
    Ok(success(out))
}
async fn create(
    State(s): State<Store>,
    h: HeaderMap,
    body: std::result::Result<Json<dto::Create>, JsonRejection>,
) -> Result<Response> {
    // Reject unauthenticated requests before acquiring SQLite's single writer.
    let _ = s.panel_owner_on(&mut *s.0.acquire().await?, &h).await?;
    let req = body.map_err(|_| INVALID)?.0.normalize()?;
    let token = h
        .get("idempotency-key")
        .map(|v| v.to_str().unwrap_or("\0").trim())
        .filter(|s| !s.is_empty());
    if token.is_some_and(|k| k.len() > 128 || !k.bytes().all(|b| (33..=126).contains(&b))) {
        return Err(Error::Contract(
            400,
            "IDEMPOTENCY_KEY_INVALID",
            "idempotency key is invalid",
        ));
    }
    let mut tx = s.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    let (data, replayed) = repo::create(&s, tx, &owner, req, token).await?;
    let mut response = success(data);
    if replayed {
        response
            .headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
    }
    Ok(response)
}
async fn remove(State(s): State<Store>, Path(id): Path<String>, h: HeaderMap) -> Result<Response> {
    let _ = s.panel_owner_on(&mut *s.0.acquire().await?, &h).await?;
    let mut tx = s.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    repo::remove(&mut tx, &owner, &uuid(&id)?).await?;
    tx.commit().await?;
    Ok(success(json!({"message":"API key deleted successfully"})))
}

async fn update(
    State(s): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
    body: std::result::Result<Json<dto::Update>, JsonRejection>,
) -> Result<Response> {
    s.panel_owner_on(&mut *s.0.acquire().await?, &h).await?;
    let id = uuid(&id)?;
    let change = body.map_err(|_| INVALID)?.0.changes()?;
    let mut tx = s.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    repo::update(&s, &mut tx, &owner, &id, change).await?;
    let mut data = repo::read(&s, &mut tx, &owner, &id, Some(language(&h))).await?;
    data["user"] = s.panel_user_on(&mut tx, &h).await?;
    tx.commit().await?;
    Ok(success(data))
}
