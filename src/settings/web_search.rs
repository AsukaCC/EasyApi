mod provider;
mod repo;
pub(crate) mod runtime;
pub(crate) use provider::Hit;
pub(crate) use repo::active;
#[cfg(feature = "legacy-postgres")]
mod migration;

use crate::{
    Store,
    auth::{
        Error,
        scoped::{AdminCredential, ScopedPermission},
    },
    proxies::null_default,
};
use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Config {
    #[serde(deserialize_with = "null_default")]
    enabled: bool,
    #[serde(deserialize_with = "null_default")]
    providers: Vec<Provider>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Provider {
    #[serde(rename = "type", deserialize_with = "null_default")]
    kind: String,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "null_default"
    )]
    api_key: String,
    #[serde(skip_deserializing)]
    api_key_configured: bool,
    quota_limit: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscribed_at: Option<i64>,
    proxy_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    quota_used: Option<i64>,
}

impl Config {
    fn validate(&self) -> Result<(), String> {
        if self.providers.len() > 10 {
            return Err("too many providers (max 10)".into());
        }
        let mut seen = std::collections::HashSet::new();
        for (i, p) in self.providers.iter().enumerate() {
            if !matches!(p.kind.as_str(), "brave" | "tavily") {
                return Err(format!("provider[{i}]: invalid provider type"));
            }
            if p.quota_limit.is_some_and(|n| n < 0) {
                return Err(format!("provider[{i}]: quota_limit must be > 0 or null"));
            }
            if !seen.insert(&p.kind) {
                return Err(format!("provider[{i}]: duplicate type {:?}", p.kind));
            }
        }
        Ok(())
    }
}

impl Store {
    pub const WEB_SEARCH_SETTING: &'static str = "web_search_emulation_config";
}
pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/settings/web-search-emulation",
            get(read).put(save),
        )
        .route(
            "/api/v1/admin/settings/web-search-emulation/test",
            post(test),
        )
        .route(
            "/api/v1/admin/settings/web-search-emulation/reset-usage",
            post(reset),
        )
}

fn private(cfg: Config) -> Response {
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        super::ok(cfg),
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
fn unavailable() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"code":500,"message":"internal error"})),
    )
        .into_response()
}

async fn accepted(db: &mut sqlx::SqliteConnection, who: &AdminCredential) -> Result<bool, Error> {
    let id = who.actor_on(db, ScopedPermission::FullAccess).await?;
    Ok(crate::admin_compliance::accepted_on(db, &id).await?)
}
async fn read(State(store): State<Store>, who: AdminCredential) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    who.actor_on(&mut tx, ScopedPermission::FullAccess).await?;
    let cfg = repo::config(&store, &mut tx).await?;
    tx.commit().await?;
    Ok(private(cfg))
}
async fn save(
    State(store): State<Store>,
    who: AdminCredential,
    body: Result<Json<Option<Config>>, JsonRejection>,
) -> Result<Response, Error> {
    let Ok(Json(cfg)) = body else {
        return Ok(super::cooldown::bad(
            "Invalid request: invalid web search configuration",
        ));
    };
    let cfg = cfg.unwrap_or_default();
    if let Err(msg) = cfg.validate() {
        return Ok(invalid("INVALID_WEB_SEARCH_CONFIG", &msg));
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if !accepted(&mut tx, &who).await? {
        return Ok(crate::admin_compliance::locked());
    }
    if let Some(kind) = repo::replace(&store, &mut tx, &cfg, true).await? {
        return Ok(invalid(
            "MISSING_API_KEY",
            &format!("provider {kind} has no API key configured"),
        ));
    }
    let saved = repo::config(&store, &mut tx).await?;
    tx.commit().await?;
    Ok(private(saved))
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Reset {
    #[serde(deserialize_with = "null_default")]
    provider_type: String,
}
async fn reset(
    State(store): State<Store>,
    who: AdminCredential,
    body: Result<Json<Option<Reset>>, JsonRejection>,
) -> Result<Response, Error> {
    let Ok(Json(body)) = body else {
        return Ok(super::cooldown::bad(
            "Invalid request: invalid provider type",
        ));
    };
    let kind = body.unwrap_or_default().provider_type;
    if kind.is_empty() {
        return Ok(super::cooldown::bad("provider_type is required"));
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if !accepted(&mut tx, &who).await? {
        return Ok(crate::admin_compliance::locked());
    }
    if !repo::reset(&mut tx, &kind).await? {
        return Ok(unavailable());
    }
    tx.commit().await?;
    Ok(Json(json!({"code":0,"message":"success"})).into_response())
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Search {
    #[serde(deserialize_with = "null_default")]
    query: String,
}
async fn test(
    State(store): State<Store>,
    who: AdminCredential,
    body: Result<Json<Option<Search>>, JsonRejection>,
) -> Result<Response, Error> {
    let Ok(Json(body)) = body else {
        return Ok(super::cooldown::bad("Invalid request: invalid query"));
    };
    let mut query = body.unwrap_or_default().query;
    if query.trim().is_empty() {
        query = "搜索今年世界大事件".into();
    }
    let mut tx = store.0.begin().await?;
    if !accepted(&mut tx, &who).await? {
        return Ok(crate::admin_compliance::locked());
    }
    let candidates = repo::candidates(&store, &mut tx, None).await?;
    tx.commit().await?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let mut failures = Vec::new();
        for candidate in candidates {
            let reason = match provider::search(&candidate, &query).await {
                Ok(results) => {
                    return super::ok(
                        json!({"provider":candidate.kind,"query":query,"results":results}),
                    )
                    .into_response();
                }
                Err(provider::Failure::Http(status)) => format!("HTTP {status}"),
                Err(provider::Failure::Network) => "network error".into(),
                Err(provider::Failure::Provider) => {
                    "invalid provider response or configuration".into()
                }
            };
            failures.push(format!("{}: {reason}", candidate.kind));
        }
        let detail = if failures.is_empty() {
            "no available provider".to_owned()
        } else {
            format!("all providers failed: {}", failures.join(", "))
        };
        super::cooldown::bad(&format!("Web search test failed: {detail}"))
    })
    .await;
    Ok(result.unwrap_or_else(|_| super::cooldown::bad("Web search test failed: timeout")))
}
