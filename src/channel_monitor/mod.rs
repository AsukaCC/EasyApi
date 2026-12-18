pub(crate) mod aggregate;
mod config;
mod dimensions;
mod errors;
mod filter;
mod metrics;
mod overview;
mod ranking;
mod repo;
pub(crate) mod sample;
mod window;
use crate::{
    Store,
    auth::{self, scoped::AdminCredential},
};
use crate::{groups, settings::channel_monitor};
use axum::extract::RawQuery;
use axum::http::HeaderMap;
use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route(
            "/api/v1/admin/channel-monitor-v2/config",
            get(read).put(update),
        )
        .route(
            "/api/v1/admin/channel-monitor-v2/dimensions",
            get(admin_summary).layer(axum::Extension(Summary::Dimensions)),
        )
        .route(
            "/api/v1/channel-monitor-v2/dimensions",
            get(user_summary).layer(axum::Extension(Summary::Dimensions)),
        )
        .route(
            "/api/v1/admin/channel-monitor-v2/users",
            get(ranking::admin),
        )
        .route("/api/v1/channel-monitor-v2/users", get(ranking::user))
        .route(
            "/api/v1/channel-monitor-v2/snapshot",
            get(overview::user).layer(axum::Extension(overview::Page::Snapshot)),
        )
        .route(
            "/api/v1/channel-monitor-v2/models",
            get(overview::user).layer(axum::Extension(overview::Page::Models)),
        )
        .route(
            "/api/v1/admin/channel-monitor-v2/snapshot",
            get(overview::admin).layer(axum::Extension(overview::Page::Snapshot)),
        )
        .route(
            "/api/v1/admin/channel-monitor-v2/models",
            get(overview::admin).layer(axum::Extension(overview::Page::Models)),
        )
        .route(
            "/api/v1/admin/channel-monitor-v2/matrix",
            get(overview::admin).layer(axum::Extension(overview::Page::Matrix)),
        )
        .route(
            "/api/v1/channel-monitor-v2/matrix",
            get(overview::user).layer(axum::Extension(overview::Page::Matrix)),
        )
        .route(
            "/api/v1/channel-monitor-v2/public/matrix",
            get(overview::public_matrix).layer(axum::middleware::from_fn_with_state(
                store.clone(),
                crate::settings::rate::public_ip,
            )),
        )
        .route(
            "/api/v1/channel-monitor-v2/errors",
            get(user_summary).layer(axum::Extension(Summary::Errors)),
        )
        .route(
            "/api/v1/admin/channel-monitor-v2/errors",
            get(admin_summary).layer(axum::Extension(Summary::Errors)),
        )
        .with_state(store)
}
enum Error {
    Auth(auth::Error),
    Locked,
    Disabled,
    Hidden,
    Invalid(String),
    Conflict,
    Storage,
}
impl Error {
    fn invalid(message: impl std::fmt::Display) -> Self {
        Self::Invalid(format!("invalid channel monitor v2 config: {message}"))
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}
impl From<auth::Error> for Error {
    fn from(e: auth::Error) -> Self {
        Self::Auth(e)
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Auth(e) => return e.into_response(),
            Self::Locked => return crate::admin_compliance::locked(),
            Self::Hidden => (StatusCode::NOT_FOUND, "Feature is disabled".into()),
            Self::Disabled => {
                let body = json!({
                    "code":403, "reason":"CHANNEL_MONITOR_DISABLED",
                    "message":"channel monitor feature is disabled"
                });
                return (StatusCode::FORBIDDEN, Json(body)).into_response();
            }
            Self::Conflict => (
                StatusCode::CONFLICT,
                "channel monitor v2 config was modified".into(),
            ),
            Self::Invalid(message) => (StatusCode::BAD_REQUEST, message),
            Self::Storage => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error".into(),
            ),
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"message":message})),
        )
            .into_response()
    }
}
async fn read(State(store): State<Store>, actor: AdminCredential) -> Result<Response, Error> {
    Ok(crate::groups::success(repo::get(&store, &actor).await?))
}
async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    input: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    Ok(crate::groups::success(
        repo::save(&store, &actor, input.ok().map(|v| v.0)).await?,
    ))
}

#[derive(Clone, Copy)]
enum Summary {
    Dimensions,
    Errors,
}
impl Summary {
    async fn load(
        self,
        db: &mut sqlx::SqliteConnection,
        q: &str,
        admin: bool,
    ) -> Result<Value, Error> {
        match self {
            Self::Dimensions => dimensions::load(db, q, admin).await,
            Self::Errors => errors::load(db, q, admin).await,
        }
    }
}
async fn admin_summary(
    axum::Extension(view): axum::Extension<Summary>,
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    repo::authorize(&mut tx, &actor).await?;
    let result = view.load(&mut tx, q.as_deref().unwrap_or(""), true).await?;
    tx.commit().await?;
    Ok(groups::success(result))
}
async fn user_summary(
    axum::Extension(view): axum::Extension<Summary>,
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    let (_, role) = store.panel_owner_role_on(&mut tx, &headers).await?;
    let admin = role == "admin";
    let settings = channel_monitor::read(&mut tx).await?;
    if !admin && !settings.user_available {
        return Err(Error::Hidden);
    }
    if !settings.runtime.channel_monitor_enabled {
        return Err(Error::Disabled);
    }
    let result = view
        .load(&mut tx, q.as_deref().unwrap_or(""), admin)
        .await?;
    tx.commit().await?;
    Ok(groups::success(result))
}
