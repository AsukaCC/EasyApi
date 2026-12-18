mod create;
mod inbox;
mod repo;
mod status;

use crate::{
    Store,
    auth::{
        Error,
        scoped::{AdminCredential, ScopedPermission},
    },
    usage_history::ListParams,
};
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
struct UserAnnouncement {
    id: String,
    title: String,
    content: String,
    notify_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    starts_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ends_at: Option<String>,
    created_at: String,
    updated_at: String,
}

pub(crate) fn router(store: Store, timezone: chrono_tz::Tz) -> Router {
    Router::new()
        .route(
            "/api/v1/announcements/public",
            get(public_banners).route_layer(axum::middleware::from_fn_with_state(
                store.clone(),
                crate::settings::rate::public_ip,
            )),
        )
        .route(
            "/api/v1/admin/announcements/{id}/read-status",
            get(move |s, h, p, q| status::handle(s, h, p, q, timezone)),
        )
        .route(
            "/api/v1/announcements",
            get(move |s, h, q| inbox::list(s, h, q, timezone)),
        )
        .route(
            "/api/v1/announcements/{id}/read",
            axum::routing::post(move |s, h, p| inbox::mark(s, h, p, timezone)),
        )
        .route(
            "/api/v1/admin/announcements",
            get(admin_list).post(create::handler),
        )
        .route(
            "/api/v1/admin/announcements/{id}",
            get(admin_detail).put(create::update).delete(admin_delete),
        )
        .with_state(store)
}

enum ItemError {
    Input(String),
    Invalid(&'static str, &'static str),
    Auth(Error),
    InvalidId,
    Missing,
    Locked,
}

impl From<Error> for ItemError {
    fn from(error: Error) -> Self {
        Self::Auth(error)
    }
}

impl From<sqlx::Error> for ItemError {
    fn from(error: sqlx::Error) -> Self {
        Self::Auth(error.into())
    }
}

impl IntoResponse for ItemError {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Self::Input(message) => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":format!("Invalid request: {message}")}),
            ),
            Self::Invalid(reason, message) => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":message,"reason":reason}),
            ),
            Self::Auth(e) => return e.into_response(),
            Self::InvalidId => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":"Invalid announcement ID"}),
            ),
            Self::Missing => (
                StatusCode::NOT_FOUND,
                json!({"code":404,"message":"announcement not found","reason":"ANNOUNCEMENT_NOT_FOUND"}),
            ),
            Self::Locked => return crate::admin_compliance::locked(),
        };
        (status, Json(body)).into_response()
    }
}

fn announcement_id(raw: &str) -> Result<String, ItemError> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| ItemError::InvalidId)
}

async fn admin_detail(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ItemError> {
    let item = repo::detail(&store.0, &actor, &raw)
        .await?
        .ok_or(ItemError::Missing)?;
    Ok(Json(json!({"code":0,"message":"success","data":item})))
}

async fn admin_delete(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Json<Value>, ItemError> {
    repo::delete(&store, &actor, &announcement_id(&raw)?).await?;
    Ok(Json(
        json!({"code":0,"message":"success","data":{"message":"Announcement deleted successfully"}}),
    ))
}

async fn admin_list(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let page = repo::admin_page(&store.0, &actor, &params).await?;
    Ok(Json(json!({"code":0,"message":"success","data":page})))
}

async fn public_banners(State(store): State<Store>) -> Result<Json<Value>, Error> {
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let items = repo::public_banners(&store.0, now.timestamp_micros()).await?;
    Ok(Json(json!({"code":0,"message":"success","data":items})))
}
