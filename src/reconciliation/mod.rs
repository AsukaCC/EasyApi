//! Native dispatch receipts; deliberately not an administrative usage-log or replay endpoint.
mod repo;
use crate::{Store, auth};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::json;

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/admin/usage/reconciliation", get(list))
        .layer(middleware::map_response(|mut r: Response| async move {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            r
        }))
        .with_state(store)
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Params {
    state: Option<String>,
    limit: Option<u8>,
    before: Option<String>,
    request_id: Option<String>,
    #[serde(rename = "timezone")]
    _timezone: Option<String>,
}
struct Filter {
    state: String,
    limit: u8,
    before: Option<(i64, String)>,
    id: Option<String>,
}
impl Filter {
    fn parse(uri: &Uri) -> Result<Self, Error> {
        let Query(q) = Query::<Params>::try_from_uri(uri).map_err(|_| Error::Bad)?;
        let limit = q.limit.unwrap_or(20);
        if !(1..=50).contains(&limit) {
            return Err(Error::Bad);
        }
        let id = q.request_id.as_deref().map(normal_id).transpose()?;
        if id.is_some() && (q.before.is_some() || q.state.is_some()) {
            return Err(Error::Bad);
        }
        let state = q.state.unwrap_or_else(|| "pending".into());
        if !matches!(
            state.as_str(),
            "pending" | "sending" | "metered" | "settled"
        ) {
            return Err(Error::Bad);
        }
        let before = q
            .before
            .map(|v| -> Result<_, Error> {
                let (t, id) = v.split_once(':').ok_or(Error::Bad)?;
                Ok((t.parse::<i64>().map_err(|_| Error::Bad)?, normal_id(id)?))
            })
            .transpose()?;
        Ok(Self {
            state,
            limit,
            before,
            id,
        })
    }
}
fn normal_id(v: &str) -> Result<String, Error> {
    uuid::Uuid::try_parse(v)
        .map(|x| x.to_string())
        .map_err(|_| Error::Bad)
}
enum Error {
    Auth(auth::Error),
    Bad,
    History,
    Storage,
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (s, r, m) = match self {
            Self::Auth(e) => return e.into_response(),
            Self::Bad => (
                StatusCode::BAD_REQUEST,
                "INVALID_FILTER",
                "Invalid receipt filter",
            ),
            Self::History => (
                StatusCode::SERVICE_UNAVAILABLE,
                "NATIVE_RECEIPTS_UNAVAILABLE",
                "Native dispatch receipts are unavailable for this installation",
            ),
            Self::Storage => (
                StatusCode::SERVICE_UNAVAILABLE,
                "RECONCILIATION_UNAVAILABLE",
                "Receipt evidence is unavailable",
            ),
        };
        (s, Json(json!({"code":s.as_u16(),"reason":r,"message":m}))).into_response()
    }
}
async fn list(
    State(s): State<Store>,
    h: HeaderMap,
    uri: Uri,
) -> Result<Json<serde_json::Value>, Error> {
    let claims = s.admin_claims(&h).map_err(Error::Auth)?;
    let mut tx = s.0.begin().await?;
    Store::admin_on(&mut tx, &claims)
        .await
        .map_err(Error::Auth)?;
    let f = Filter::parse(&uri)?;
    let page = repo::page(&mut tx, &f).await?;
    tx.commit().await?;
    Ok(Json(json!({"code":0,"message":"success","data":page})))
}
