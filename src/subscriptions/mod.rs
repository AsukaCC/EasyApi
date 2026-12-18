mod activate;
mod admin;
mod admin_batch;
mod assign;
mod bulk_action;
mod consume;
mod expiry;
mod extend;
mod lifecycle;
#[cfg(feature = "legacy-postgres")]
pub use consume::fingerprint as reset_fingerprint;
pub use expiry::expire_and_activate;
pub use expiry::run_expiry_reminders;
#[cfg(feature = "legacy-postgres")]
pub use extend::{checked_receipt, legacy_extend_namespace};
mod payment;
pub(crate) use payment::fulfill_imported_payment_grant;
mod pending;
mod progress;
mod repo;
mod reset_quota;
use crate::{Store, auth};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(crate) fn router(store: Store, zone: Tz) -> Router {
    Router::new()
        .route("/api/v1/subscriptions", get(list::<false>))
        .route("/api/v1/subscriptions/active", get(list::<true>))
        .route(
            "/api/v1/subscriptions/progress",
            get(progress::member::<false>),
        )
        .route(
            "/api/v1/subscriptions/summary",
            get(progress::member::<true>),
        )
        .route("/api/v1/subscriptions/pending", get(mine_pending))
        .route(
            "/api/v1/subscriptions/pending/{id}/activate-now",
            axum::routing::post(activate::handler),
        )
        .route(
            "/api/v1/subscriptions/{id}/reset-card",
            axum::routing::post(consume::handler),
        )
        .route("/api/v1/admin/subscriptions/pending", get(admin_pending))
        .route("/api/v1/admin/subscriptions", get(admin::page))
        .route(
            "/api/v1/admin/users/{id}/subscriptions",
            get(admin::user_list),
        )
        .route(
            "/api/v1/admin/groups/{id}/subscriptions",
            get(admin::group_page),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}/progress",
            get(progress::one),
        )
        .route(
            "/api/v1/admin/subscriptions/bulk-action",
            axum::routing::post(admin_batch::handler::<bulk_action::Input>)
                .layer(axum::Extension(admin_batch::RunningActions::default())),
        )
        .route(
            "/api/v1/admin/subscriptions/assign",
            axum::routing::post(assign::handler),
        )
        .route(
            "/api/v1/admin/subscriptions/bulk-assign",
            axum::routing::post(assign::bulk::handler),
        )
        .route(
            "/api/v1/admin/subscriptions/reset-weekly",
            axum::routing::post(admin_batch::handler::<admin_batch::Weekly>),
        )
        .route(
            "/api/v1/admin/subscriptions/reset-cards/issue",
            axum::routing::post(admin_batch::handler::<admin_batch::Issue>),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}/extend",
            axum::routing::post(extend::handler),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}/reset-quota",
            axum::routing::post(reset_quota::handler),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}",
            get(admin::detail).delete(lifecycle::handler::<false>),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}/revoke",
            axum::routing::post(lifecycle::handler::<false>),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}/restore",
            axum::routing::post(lifecycle::handler::<true>),
        )
        .layer(axum::middleware::map_response(
            |mut r: Response| async move {
                r.headers_mut()
                    .insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
                r
            },
        ))
        .with_state((store, zone))
}
enum Error {
    Auth(auth::Error),
    InProgress,
    Disabled,
    Unproven,
    Rejected(StatusCode, &'static str, &'static str),
    Storage,
    Internal,
    InvalidId,
    ProgressNotFound,
    BadRequest(&'static str),
}
type Result<T> = std::result::Result<T, Error>;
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
        let (s, msg) = match self {
            Self::Auth(e) => return e.into_response(),
            Self::InProgress => return (StatusCode::CONFLICT, [(header::RETRY_AFTER, "1")],Json(json!({"code":409,"reason":"IDEMPOTENCY_IN_PROGRESS","message":"idempotent request is still processing","metadata":{"retry_after":"1"}}))).into_response(),
            Self::Rejected(status, reason, msg) => {
                return (
                    status,
                    Json(json!({"code":status.as_u16(),"reason":reason,"message":msg})),
                )
                    .into_response();
            }
            Self::Disabled => (StatusCode::NOT_FOUND, "Feature is disabled"),
            Self::Unproven => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Subscription history has not been verified",
            ),
            Self::Storage => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Subscriptions temporarily unavailable",
            ),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal error"),
            Self::InvalidId => (StatusCode::BAD_REQUEST, "Invalid subscription ID"),
            Self::ProgressNotFound => (StatusCode::NOT_FOUND, "Subscription not found"),
            Self::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
        };
        (s, Json(json!({"code":s.as_u16(),"message":msg}))).into_response()
    }
}
fn ok(data: Value) -> Json<Value> {
    Json(json!({"code":0,"message":"success","data":data}))
}
fn time(us: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp_micros(us).ok_or(Error::Storage)
}
fn stamp(us: i64) -> Result<String> {
    Ok(time(us)?.to_rfc3339_opts(SecondsFormat::AutoSi, true))
}

async fn owner(
    store: &Store,
    db: &mut SqliteConnection,
    h: &HeaderMap,
    cards: bool,
) -> Result<String> {
    let (uid, role) = store.panel_owner_role_on(db, h).await?;
    repo::policy(db, role == "admin", cards).await?;
    Ok(uid)
}
async fn list<const ACTIVE: bool>(
    State((store, zone)): State<(Store, Tz)>,
    h: HeaderMap,
) -> Result<Json<Value>> {
    let mut tx = store.0.begin().await?;
    let uid = owner(&store, &mut tx, &h, true).await?;
    let lang = h
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let data = repo::list(&mut tx, &uid, lang, ACTIVE, zone, now).await?;
    tx.commit().await?;
    Ok(ok(data))
}
async fn mine_pending(State((store, _)): State<(Store, Tz)>, h: HeaderMap) -> Result<Json<Value>> {
    let mut tx = store.0.begin().await?;
    let uid = owner(&store, &mut tx, &h, false).await?;
    let data = pending::list(&mut tx, Some(&uid), &Default::default()).await?;
    tx.commit().await?;
    Ok(ok(data))
}
async fn admin_pending(
    State((store, _)): State<(Store, Tz)>,
    h: HeaderMap,
    Query(f): Query<pending::Filters>,
) -> Result<Json<Value>> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    repo::policy(&mut tx, true, false).await?;
    let data = pending::list(&mut tx, None, &f).await?;
    tx.commit().await?;
    Ok(ok(data))
}
