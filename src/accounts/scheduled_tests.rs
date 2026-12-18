//! The scheduled-tests panel consumes raw objects and nullable lists.
pub(super) mod legacy;
mod repo;
mod worker;
use super::{Error, account_id};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    cron::Schedule,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Sqlite, Transaction};
pub(super) use worker::Claim;
pub use worker::run_scheduled_account_tests;
type Result<T> = axum::response::Result<T>;

pub(super) fn router() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/accounts/{id}/scheduled-test-plans",
            get(by_account),
        )
        .route("/api/v1/admin/scheduled-test-plans", post(create))
        .route(
            "/api/v1/admin/scheduled-test-plans/{id}",
            put(edit).delete(remove),
        )
        .route(
            "/api/v1/admin/scheduled-test-plans/{id}/results",
            get(results),
        )
}
fn raw(data: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response()
}
fn id(input: &str, label: &'static str) -> Result<String> {
    account_id(input).map_err(|_| Error::Bad(label).into())
}
async fn tx(
    store: &Store,
    actor: &AdminCredential,
    write: bool,
) -> Result<Transaction<'static, Sqlite>> {
    let mut tx = if write {
        store.0.begin_with("BEGIN IMMEDIATE").await
    } else {
        store.0.begin().await
    }
    .map_err(Error::from)?;
    let owner = actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if write
        && !crate::admin_compliance::accepted_on(&mut tx, &owner)
            .await
            .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok(tx)
}
#[derive(Default, Deserialize)]
struct Fields {
    model_id: Option<String>,
    cron_expression: Option<String>,
    enabled: Option<bool>,
    max_results: Option<i64>,
    auto_recover: Option<bool>,
}
#[derive(Deserialize)]
struct Create {
    account_id: String,
    #[serde(flatten)]
    fields: Fields,
}
#[derive(Deserialize)]
struct Limit {
    limit: Option<String>,
}
fn clock() -> DateTime<Utc> {
    DateTime::from(std::time::SystemTime::now())
}
fn stamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}
fn next_run(spec: &str, zone: Tz, from: DateTime<Utc>) -> Result<String> {
    let schedule = Schedule::parse(spec, zone).ok_or(Error::Bad(
        "invalid cron expression: expected a valid five-field cron schedule",
    ))?;
    Ok(schedule
        .next(from)
        .map(stamp)
        .unwrap_or_else(|| "0001-01-01T00:00:00Z".into()))
}
async fn by_account(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(input): Path<String>,
) -> Result<Response> {
    let mut tx = tx(&store, &actor, false).await?;
    let data = repo::list(&mut tx, &id(&input, "invalid account id")?).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(raw(data))
}
async fn results(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(input): Path<String>,
    Query(p): Query<Limit>,
) -> Result<Response> {
    let mut tx = tx(&store, &actor, false).await?;
    let limit = p
        .limit
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(50);
    let data = repo::results(&mut tx, &store.1, &id(&input, "invalid plan id")?, limit).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(raw(data))
}
async fn create(
    State(store): State<Store>,
    actor: AdminCredential,
    Extension(zone): Extension<Tz>,
    body: std::result::Result<Json<Create>, JsonRejection>,
) -> Result<Response> {
    let mut tx = tx(&store, &actor, true).await?;
    let Json(form) = body.map_err(|_| Error::Bad("invalid scheduled test plan"))?;
    let account = id(&form.account_id, "invalid account id")?;
    let fields = form.fields;
    let spec = fields
        .cron_expression
        .filter(|s| !s.is_empty())
        .ok_or(Error::Bad("cron_expression is required"))?;
    let now = clock();
    let plan = repo::Plan {
        id: uuid::Uuid::now_v7().to_string(),
        account_id: account,
        model_id: fields.model_id.unwrap_or_default(),
        next_run_at: Some(next_run(&spec, zone, now)?),
        cron_expression: spec,
        enabled: fields.enabled.unwrap_or(true),
        auto_recover: fields.auto_recover.unwrap_or(false),
        max_results: fields.max_results.filter(|v| *v > 0).unwrap_or(50),
        last_run_at: None,
        created_at: stamp(now),
        updated_at: stamp(now),
    };
    repo::insert(&mut tx, &plan).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(raw(plan.dto()))
}
async fn edit(
    State(store): State<Store>,
    actor: AdminCredential,
    Extension(zone): Extension<Tz>,
    Path(input): Path<String>,
    body: std::result::Result<Json<Fields>, JsonRejection>,
) -> Result<Response> {
    let mut tx = tx(&store, &actor, true).await?;
    let key = id(&input, "invalid plan id")?;
    let mut p = repo::find(&mut tx, &key).await?.ok_or(Error::ProxyFailure(
        StatusCode::NOT_FOUND,
        "",
        "plan not found",
    ))?;
    let Json(fields) = body.map_err(|_| Error::Bad("invalid scheduled test plan"))?;
    if let Some(v) = fields.model_id.filter(|s| !s.is_empty()) {
        p.model_id = v;
    }
    if let Some(v) = fields.cron_expression.filter(|s| !s.is_empty()) {
        p.cron_expression = v;
    }
    if let Some(v) = fields.enabled {
        p.enabled = v;
    }
    if let Some(v) = fields.auto_recover {
        p.auto_recover = v;
    }
    if let Some(v) = fields.max_results.filter(|v| *v > 0) {
        p.max_results = v;
    }
    let now = clock();
    p.next_run_at = Some(next_run(&p.cron_expression, zone, now)?);
    p.updated_at = stamp(now);
    repo::update(&mut tx, &p).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(raw(p.dto()))
}
async fn remove(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(input): Path<String>,
) -> Result<Response> {
    let mut tx = tx(&store, &actor, true).await?;
    repo::remove(&mut tx, &id(&input, "invalid plan id")?).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(raw(json!({"message":"deleted"})))
}
