mod catalog;
pub(crate) use catalog::runtime::{Config as PricingConfig, Runtime as PricingRuntime};
pub(crate) use catalog::{Catalog, LongContext, Prices};
mod available;
mod config;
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
    extract::{RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/channels/available", get(available::get))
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
