mod body;
mod clear;
pub(crate) mod key_lifecycle;
mod redact;
pub(crate) use redact::sensitive_field;
mod repo;
pub(crate) mod retention;
mod scoped_request;
pub(crate) use scoped_request::KeyRequest;

use crate::{
    Store,
    auth::{Error as AuthError, scoped::AdminReader},
    usage_history::{ListParams, list_pagination},
};
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/admin/audit-logs", get(list))
        .route("/api/v1/admin/audit-logs/{id}", get(detail))
        .route(
            "/api/v1/admin/audit-logs/clear",
            get(|| async { Error::Invalid("Invalid audit log id") }).post(clear::clear),
        )
        .with_state(store)
}

enum Error {
    Invalid(&'static str),
    Missing,
    Storage,
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Invalid(msg)=>(StatusCode::BAD_REQUEST,Json(json!({"code":400,"message":msg}))).into_response(),
            Self::Missing=>(StatusCode::NOT_FOUND,Json(json!({"code":404,"reason":"AUDIT_LOG_NOT_FOUND","message":"audit log not found"}))).into_response(),
            Self::Storage=>AuthError::Unavailable.into_response(),
        }
    }
}
fn ok(data: Value) -> Json<Value> {
    Json(json!({"code":0,"message":"success","data":data}))
}

async fn list(
    _: AdminReader,
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let (page, size) = list_pagination(&params, 1000);
    let size = size.min(200);
    let (total, items) = repo::list(&store, &params, page, size).await?;
    let pages = (total / size + i64::from(total % size != 0)).max(1);
    Ok(ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":pages}),
    ))
}
async fn detail(
    _: AdminReader,
    State(store): State<Store>,
    Path(id): Path<String>,
) -> Result<Json<Value>, Error> {
    let id =
        uuid::Uuid::parse_str(id.trim()).map_err(|_| Error::Invalid("Invalid audit log id"))?;
    Ok(ok(repo::detail(&store, id).await?))
}
