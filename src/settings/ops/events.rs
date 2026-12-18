mod filter;
mod repo;
use super::{
    AdminCredential, Error, IntoResponse, Json, JsonRejection, Response, Router, State, StatusCode,
    Store, Value, authorize, get, json,
};
use crate::auth::scoped::ScopedPermission::{OpsAlertsRead, OpsAlertsWrite};
use crate::settings::{cooldown::bad, ok};
use axum::{
    extract::{Path, RawQuery},
    routing::{post, put},
};
use chrono::DateTime;

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/ops/alert-events", get(list))
        .route("/api/v1/admin/ops/alert-events/{id}", get(detail))
        .route("/api/v1/admin/ops/alert-events/{id}/status", put(resolve))
        .route("/api/v1/admin/ops/alert-silences", post(silence))
}
type Body = Result<Json<Value>, JsonRejection>;
async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, OpsAlertsRead, false).await? {
        return Ok(response);
    }
    let filter = match filter::Filter::parse(raw.as_deref().unwrap_or(""), repo::now_us()) {
        Ok(f) => f,
        Err(msg) => return Ok(bad(msg)),
    };
    let items = repo::list(&mut tx, filter).await?;
    tx.commit().await?;
    Ok(ok(items).into_response())
}
async fn detail(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, OpsAlertsRead, false).await? {
        return Ok(response);
    }
    let Some(id) = super::parse_id(&raw) else {
        return Ok(bad("Invalid event ID"));
    };
    let item = repo::detail(&mut tx, id).await?;
    tx.commit().await?;
    Ok(match item{
        Some(row)=>ok(row).into_response(),
        None=>(StatusCode::NOT_FOUND,Json(json!({"code":404,"reason":"OPS_ALERT_EVENT_NOT_FOUND","message":"alert event not found"}))).into_response(),
    })
}
async fn resolve(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw): Path<String>,
    body: Body,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, OpsAlertsWrite, true).await? {
        return Ok(response);
    }
    let Some(id) = super::parse_id(&raw) else {
        return Ok(bad("Invalid event ID"));
    };
    let Ok(Json(input)) = body else {
        return Ok(bad("Invalid request body"));
    };
    #[derive(Default, serde::Deserialize)]
    struct Status {
        status: Option<String>,
    }
    let Ok(input) = super::decode::<Status>(input) else {
        return Ok(bad("Invalid request body"));
    };
    let status = input.status.as_deref().unwrap_or("").trim();
    if !matches!(status, "resolved" | "manual_resolved") {
        return Ok(bad("Invalid status"));
    }
    repo::resolve(&mut tx, id, status).await?;
    tx.commit().await?;
    Ok(ok(json!({"updated":true})).into_response())
}
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Draft {
    rule_id: String,
    platform: String,
    group_id: Option<String>,
    region: Option<String>,
    until: String,
    reason: String,
}
struct SilenceInput {
    rule_id: String,
    platform: String,
    group_id: Option<String>,
    region: Option<String>,
    until_us: i64,
    reason: String,
}
fn invalid(reason: &str, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"code":400,"reason":reason,"message":message})),
    )
        .into_response()
}
impl Draft {
    fn normalized(self) -> Result<SilenceInput, Response> {
        let until =
            DateTime::parse_from_rfc3339(self.until.trim()).map_err(|_| bad("Invalid until"))?;
        if self.rule_id.is_empty() {
            return Err(invalid("INVALID_RULE_ID", "invalid rule id"));
        }
        let platform = self.platform.trim().to_owned();
        if platform.is_empty() {
            return Err(invalid("INVALID_PLATFORM", "invalid platform"));
        }
        if until.timestamp() == -62135596800 && until.timestamp_subsec_nanos() == 0 {
            return Err(invalid("INVALID_UNTIL", "invalid until"));
        }
        let rule_id = super::parse_id(&self.rule_id).ok_or_else(super::internal)?;
        let group_id = self
            .group_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| super::parse_id(s).ok_or_else(super::internal))
            .transpose()?;
        Ok(SilenceInput {
            rule_id,
            platform,
            group_id,
            region: self
                .region
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            until_us: until.timestamp_micros(),
            reason: self.reason.trim().into(),
        })
    }
}
async fn silence(
    State(store): State<Store>,
    credential: AdminCredential,
    body: Body,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = match authorize(&store, &credential, &mut tx, OpsAlertsWrite, true).await? {
        Ok(actor) => actor,
        Err(response) => return Ok(response),
    };
    let Ok(Json(input)) = body else {
        return Ok(bad("Invalid request body"));
    };
    let Ok(draft) = super::decode::<Draft>(input) else {
        return Ok(bad("Invalid request body"));
    };
    let input = match draft.normalized() {
        Ok(s) => s,
        Err(response) => return Ok(response),
    };
    let data = match repo::silence(&mut tx, input, actor).await {
        Ok(data) => data,
        Err(sqlx::Error::Database(_)) => return Ok(super::internal()),
        Err(err) => return Err(err.into()),
    };
    tx.commit().await?;
    Ok(ok(data).into_response())
}
