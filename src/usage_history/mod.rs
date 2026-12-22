//! Panel usage history (JWT), intentionally separate from personal-key /v1/usage.
mod admin;
pub(crate) use admin::{
    account_window_cost, account_window_tokens, attach_grok_quota_stats, attach_window_costs,
    archived_profit, authorize_account_usage,
};
mod batch_keys;
mod charts;
mod daily;
mod key_lookup;
mod measures;
pub(crate) use daily::parse_days;
pub(crate) use key_lookup::attach_key_charts;
mod dashboard;
mod errors;
mod filters;
pub(crate) use filters::{Params as ListParams, pagination as list_pagination};
pub(crate) use filters::{midnight, postgres_wall, wall, wall_instant};
pub(crate) use repo::receipt_units;
mod record;
mod repo;
use crate::{Store, auth};
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono_tz::Tz;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Error>;
enum Error {
    Receipt(crate::proxies::Error),
    CleanupRange(i64),
    CleanupProcessing(Option<i64>),
    Auth(auth::Error),
    Http(u16, &'static str, &'static str),
    Storage,
}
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
const INCOMPLETE: Error = Error::Http(
    503,
    "USAGE_HISTORY_INCOMPLETE",
    "Detailed usage history is incomplete for this scope",
);
const NOT_FOUND: Error = Error::Http(404, "USAGE_LOG_NOT_FOUND", "usage log not found");
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let range_message;
        let (status, reason, msg) = match self {
            Self::CleanupProcessing(seconds) => {
                let mut body = json!({"code":409,"reason":"IDEMPOTENCY_IN_PROGRESS","message":"idempotent request is still processing"});
                if let Some(s) = seconds {
                    body["metadata"] = json!({"retry_after":s.to_string()});
                }
                let mut res = (StatusCode::CONFLICT, Json(body)).into_response();
                if let Some(s) = seconds {
                    res.headers_mut().insert(header::RETRY_AFTER, s.into());
                }
                return res;
            }
            Self::Receipt(e) => return e.into_response(),
            Self::CleanupRange(days) => {
                range_message = format!("date range exceeds {days} days");
                (400, "USAGE_CLEANUP_RANGE_TOO_LARGE", range_message.as_str())
            }
            Self::Auth(e) => return e.into_response(),
            Self::Http(s, r, m) => (s, r, m),
            Self::Storage => (503, "", "Usage history unavailable"),
        };
        let mut v = json!({"code":status,"message":msg});
        if !reason.is_empty() {
            v["reason"] = json!(reason)
        }
        (
            StatusCode::from_u16(status).expect("static status"),
            [(header::CACHE_CONTROL, "no-store")],
            Json(v),
        )
            .into_response()
    }
}
fn ok(v: Value) -> Response {
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"code":0,"message":"success","data":v})),
    )
        .into_response()
}
pub(crate) fn router(store: Store, zone: Tz) -> Router {
    Router::new()
        .merge(admin::routes())
        .route("/api/v1/user/api-keys/{id}/usage/daily", get(daily::read))
        .route(
            "/api/v1/usage/dashboard/api-keys-usage",
            axum::routing::post(batch_keys::read),
        )
        .route("/api/v1/usage/dashboard/stats", get(dashboard::stats))
        .route("/api/v1/usage", get(|s, q, h| report(s, q, h, View::List)))
        .route(
            "/api/v1/usage/stats",
            get(|s, q, h| report(s, q, h, View::Stats)),
        )
        .route(
            "/api/v1/usage/dashboard/trend",
            get(|s, q, h| report(s, q, h, View::Trend)),
        )
        .route(
            "/api/v1/usage/dashboard/models",
            get(|s, q, h| report(s, q, h, View::Models)),
        )
        .route(
            "/api/v1/usage/dashboard/snapshot-v2",
            get(|s, q, h| report(s, q, h, View::Snapshot)),
        )
        .route("/api/v1/usage/errors", get(errors::list))
        .route("/api/v1/usage/errors/{id}", get(errors::detail))
        .route("/api/v1/usage/{id}", get(detail))
        .with_state((store, zone))
}
enum View {
    List,
    Stats,
    Trend,
    Models,
    Snapshot,
}
async fn report(
    State((s, zone)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
    view: View,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    let params = filters::Params::parse(raw.as_deref().unwrap_or(""));
    let mut filters = filters::Filters::parse(&params, zone, !matches!(view, View::List))?;
    filters.archive = repo::check(&mut tx, &owner, &filters).await?;
    let data = match view {
        View::Trend | View::Models | View::Snapshot => {
            charts::read(
                &mut tx,
                &owner,
                &filters,
                zone,
                charts::Options::parse(&params, view)?,
            )
            .await?
        }
        View::Stats => repo::stats(&mut tx, &owner, &filters).await?,
        View::List => {
            let user = s.panel_user_on(&mut tx, &h).await?;
            repo::list(
                &mut tx,
                &owner,
                &filters,
                &user,
                h.get(header::ACCEPT_LANGUAGE)
                    .and_then(|s| s.to_str().ok())
                    .unwrap_or(""),
            )
            .await?
        }
    };
    tx.commit().await?;
    Ok(ok(data))
}
async fn detail(
    State((s, _)): State<(Store, Tz)>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    let id = filters::uuid(&id, "Invalid usage ID")?;
    let data = repo::detail(&mut tx, &owner, &id).await?;
    tx.commit().await?;
    Ok(ok(data))
}
