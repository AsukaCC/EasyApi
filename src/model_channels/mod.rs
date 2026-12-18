mod catalog;
pub(crate) use catalog::runtime::{Config as PricingConfig, Runtime as PricingRuntime};
pub(crate) use catalog::{Catalog, LongContext, Prices};
mod available;
mod config;
mod plaza;
mod repo;
mod supported;
pub(crate) use repo::{BillingChannel, BillingSource, Routing, billing_channel, routing};

use crate::{
    Store,
    auth::{self, scoped::AdminCredential},
    usage_history::ListParams,
};
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

pub(crate) fn router(store: Store, _zone: chrono_tz::Tz) -> Router {
    Router::new()
        .route("/api/v1/admin/channels", get(list).post(create))
        .route(
            "/api/v1/admin/channels/{id}",
            get(detail).put(update).delete(remove),
        )
        .route(
            "/api/v1/admin/channels/pricing/sync-models",
            get(sync_models),
        )
        .route("/api/v1/admin/channels/model-pricing", get(model_pricing))
        .with_state(store)
}

enum Error {
    Page(StatusCode, &'static str),
    Http(StatusCode, &'static str, &'static str),
    Auth(auth::Error),
    Pricing(crate::groups::Error),
    Locked,
}
type Result<T> = std::result::Result<T, Error>;
const INVALID: Error = Error::Http(
    StatusCode::BAD_REQUEST,
    "VALIDATION_ERROR",
    "Invalid channel configuration",
);
const MISSING: Error = Error::Http(
    StatusCode::NOT_FOUND,
    "CHANNEL_NOT_FOUND",
    "channel not found",
);
impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Self::Auth(e.into())
    }
}
impl From<auth::Error> for Error {
    fn from(e: auth::Error) -> Self {
        Self::Auth(e)
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Page(s, m) => (s, Json(json!({"code":s.as_u16(),"message":m}))).into_response(),
            Self::Http(s, r, m) => {
                (s, Json(json!({"code":s.as_u16(),"reason":r,"message":m}))).into_response()
            }
            Self::Auth(e) => e.into_response(),
            Self::Pricing(e) => e.into_response(),
            Self::Locked => crate::admin_compliance::locked(),
        }
    }
}
fn success(data: Value) -> Json<Value> {
    Json(json!({"code":0,"message":"success","data":data}))
}
fn channel_id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|v| v.to_string())
        .map_err(|_| {
            Error::Http(
                StatusCode::BAD_REQUEST,
                "INVALID_CHANNEL_ID",
                "Invalid channel ID",
            )
        })
}

async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(query): RawQuery,
) -> Result<Json<Value>> {
    let params = ListParams::parse(query.as_deref().unwrap_or(""));
    repo::list(&store, &actor, &params).await.map(success)
}
async fn detail(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    repo::detail(&store, &actor, &channel_id(&id)?)
        .await
        .map(success)
}
type Body = std::result::Result<Json<config::Patch>, JsonRejection>;
async fn create(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Body,
) -> Result<Json<Value>> {
    repo::save(&store, &actor, None, body.map_err(|_| INVALID)?.0)
        .await
        .map(success)
}
async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    body: Body,
) -> Result<Json<Value>> {
    repo::save(
        &store,
        &actor,
        Some(channel_id(&id)?),
        body.map_err(|_| INVALID)?.0,
    )
    .await
    .map(success)
}
async fn remove(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    repo::remove(&store, &actor, &channel_id(&id)?).await?;
    Ok(success(json!({"message":"Channel deleted successfully"})))
}

async fn sync_models(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(query): RawQuery,
) -> Result<Response> {
    repo::authorize_read(&store, &actor).await?;
    let params = ListParams::parse(query.as_deref().unwrap_or(""));
    let platform = params.raw("platform").trim().to_lowercase();
    let provider = match platform.as_str() {
        "openai" => "openai",
        _ => {
            let (reason, message) = if platform.is_empty() {
                (
                    "MISSING_PARAMETER",
                    "platform parameter is required".to_owned(),
                )
            } else {
                (
                    "UNSUPPORTED_PLATFORM",
                    format!("unsupported platform: {platform}"),
                )
            };
            return Ok((StatusCode::BAD_REQUEST,Json(json!({"code":400,"message":message,"reason":reason,"metadata":{"param":"platform"}}))).into_response());
        }
    };
    Ok(
        success(json!({"models":store.8.price_catalog.snapshot().models(provider)}))
            .into_response(),
    )
}

async fn model_pricing(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(query): RawQuery,
) -> Result<Response> {
    repo::authorize_read(&store, &actor).await?;
    let params = ListParams::parse(query.as_deref().unwrap_or(""));
    let model = params.raw("model").trim();
    if model.is_empty() {
        let error = json!({
            "code": 400, "reason": "MISSING_PARAMETER",
            "message": "model parameter is required", "metadata": {"param": "model"}
        });
        return Ok((StatusCode::BAD_REQUEST, Json(error)).into_response());
    }
    if !crate::accounts::dispatch::retired(model)
        && let Some(prices) = store.8.price_catalog.snapshot().default_prices(model)
    {
        return Ok(success(prices).into_response());
    }
    Ok(success(json!({"found":false})).into_response())
}

pub(crate) use repo::messages_features;
