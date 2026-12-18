pub(crate) mod access;
mod config;
use crate::auth::scoped::ScopedPermission::FullAccess;
#[cfg(feature = "legacy-postgres")]
pub use config::project_legacy_logging;
pub(super) use config::retention_days;
mod output;
mod repo;
pub(in crate::settings::ops) use config::KEY as CONFIG_KEY;
mod sink;
use super::{
    AdminCredential, Error, IntoResponse, Json, JsonRejection, Response, Router, State, StatusCode,
    Store, Value, authorize, get, json,
};
use crate::{
    settings::{cooldown::bad, ok},
    usage_history::{ListParams, list_pagination},
};
use axum::{extract::RawQuery, routing::post};
use chrono::{DateTime, Utc};
use serde::Deserialize;
pub(crate) use sink::Sink;
use std::collections::BTreeMap;

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/ops/runtime/logging",
            get(config::read).put(config::update),
        )
        .route(
            "/api/v1/admin/ops/runtime/logging/reset",
            post(config::reset),
        )
        .route("/api/v1/admin/ops/system-logs", get(list))
        .route("/api/v1/admin/ops/system-logs/health", get(health))
        .route("/api/v1/admin/ops/system-logs/cleanup", post(cleanup))
}

async fn health(
    State(store): State<Store>,
    credential: AdminCredential,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, FullAccess, false).await? {
        return Ok(response);
    }
    tx.commit().await?;
    Ok(ok(store.2.system_logs.health()).into_response())
}

const FIELDS: [&str; 11] = [
    "host",
    "level",
    "component",
    "request_id",
    "client_request_id",
    "user_id",
    "api_key_id",
    "account_id",
    "platform",
    "model",
    "q",
];
fn id_error(field: &str) -> Option<&'static str> {
    match field {
        "user_id" => Some("Invalid user_id"),
        "api_key_id" => Some("Invalid api_key_id"),
        "account_id" => Some("Invalid account_id"),
        _ => None,
    }
}

#[derive(Default)]
struct Filter {
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    values: BTreeMap<&'static str, String>,
}
impl Filter {
    fn exact(&mut self, key: &'static str, raw: &str) -> Result<(), &'static str> {
        let value = raw.trim();
        if value.is_empty() {
            return Ok(());
        }
        let value = match id_error(key) {
            Some(error) => super::parse_id(value).ok_or(error)?,
            _ => value.to_owned(),
        };
        self.values.insert(key, value);
        Ok(())
    }
}

async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, FullAccess, false).await? {
        return Ok(response);
    }
    let query = ListParams::parse(raw.as_deref().unwrap_or(""));
    let now = DateTime::from(std::time::SystemTime::now());
    let (start, end) = match super::dashboard::time_range(&query, now) {
        Ok(times) => times,
        Err(e) => return Ok(bad(e)),
    };
    let mut filter = Filter {
        start: Some(start),
        end: Some(end),
        ..Default::default()
    };
    for key in FIELDS {
        if let Err(e) = filter.exact(key, query.raw(key)) {
            return Ok(bad(e));
        }
    }
    let (page, size) = list_pagination(&query, 200);
    repo::ready(&mut tx).await?;
    let Ok(data) = repo::list(&mut tx, &filter, page, size).await else {
        return Ok(failed(
            "OPS_SYSTEM_LOG_LIST_FAILED",
            "Failed to list system logs",
        ));
    };
    tx.commit().await?;
    Ok(ok(data).into_response())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Cleanup {
    start_time: String,
    end_time: String,
    host: String,
    level: String,
    component: String,
    request_id: String,
    client_request_id: String,
    user_id: Option<String>,
    api_key_id: Option<String>,
    account_id: Option<String>,
    platform: String,
    model: String,
    q: String,
}
fn failed(reason: &str, message: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"code":500,"reason":reason,"message":message})),
    )
        .into_response()
}
fn invalid(reason: &str, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"code":400,"reason":reason,"message":message})),
    )
        .into_response()
}
impl Cleanup {
    fn filter(&self) -> Result<Filter, Response> {
        let time = |value: &str, error| {
            if value.trim().is_empty() {
                return Ok(None);
            }
            DateTime::parse_from_rfc3339(value.trim())
                .map(|v| Some(v.to_utc()))
                .map_err(|_| bad(error))
        };
        let start = time(&self.start_time, "Invalid start_time")?;
        let end = time(&self.end_time, "Invalid end_time")?;
        if self.api_key_id.as_deref() == Some("") {
            return Err(bad("Invalid api_key_id"));
        }
        if start.zip(end).is_some_and(|(s, e)| s > e) {
            return Err(invalid(
                "OPS_SYSTEM_LOG_CLEANUP_INVALID_RANGE",
                "invalid time range",
            ));
        }
        let nonzero =
            |v: &DateTime<Utc>| v.timestamp() != -62_135_596_800 || v.timestamp_subsec_nanos() != 0;
        let mut filter = Filter {
            start: start.filter(nonzero),
            end: end.filter(nonzero),
            ..Default::default()
        };
        for (k, v) in [
            ("host", &self.host),
            ("level", &self.level),
            ("component", &self.component),
            ("request_id", &self.request_id),
            ("client_request_id", &self.client_request_id),
            ("platform", &self.platform),
            ("model", &self.model),
            ("q", &self.q),
        ] {
            filter.exact(k, v).map_err(bad)?;
        }
        for (k, v) in [
            ("user_id", &self.user_id),
            ("api_key_id", &self.api_key_id),
            ("account_id", &self.account_id),
        ] {
            if let Some(v) = v {
                filter.exact(k, v).map_err(|_| {
                    failed(
                        "OPS_SYSTEM_LOG_CLEANUP_FAILED",
                        "Failed to cleanup system logs",
                    )
                })?
            }
        }
        if filter.values.is_empty() && filter.start.is_none() && filter.end.is_none() {
            return Err(invalid(
                "OPS_SYSTEM_LOG_CLEANUP_FILTER_REQUIRED",
                "cleanup requires at least one filter condition",
            ));
        }
        Ok(filter)
    }
}

async fn cleanup(
    State(store): State<Store>,
    credential: AdminCredential,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = match authorize(&store, &credential, &mut tx, FullAccess, true).await? {
        Ok(actor) => actor,
        Err(r) => return Ok(r),
    };
    let Ok(Json(input)) = body else {
        return Ok(bad("Invalid request body"));
    };
    let Ok(draft) = super::decode::<Cleanup>(input) else {
        return Ok(bad("Invalid request body"));
    };
    let filter = match draft.filter() {
        Ok(f) => f,
        Err(r) => return Ok(r),
    };
    repo::ready(&mut tx).await?;
    let Ok((deleted, audited)) = repo::cleanup(&mut tx, &filter, &actor).await else {
        return Ok(failed(
            "OPS_SYSTEM_LOG_CLEANUP_FAILED",
            "Failed to cleanup system logs",
        ));
    };
    tx.commit().await?;
    if !audited {
        store.log_warning("ops.system_logs", "System log cleanup audit failed");
    }
    Ok(ok(json!({"deleted":deleted})).into_response())
}
