#[cfg(feature = "legacy-postgres")]
mod import;
#[cfg(feature = "legacy-postgres")]
pub(super) use import::import_config;
mod config;
mod delete_filter;
mod event_http;
mod events;
mod guard;
mod metrics;
mod probe;
mod queue;
mod repo;
mod scanner;
mod status;
mod transcript;
mod worker;
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies::{self, Error as Fault},
};
use axum::{
    Router,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
pub(crate) use guard::{Runtime, audit, policy_for};
use serde_json::{Value, json};

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/prompt-audit/runtime", get(status::read))
        .route("/api/v1/admin/prompt-audit/events", get(event_http::list))
        .route(
            "/api/v1/admin/prompt-audit/events/{id}",
            get(event_http::detail).delete(event_http::delete),
        )
        .route(
            "/api/v1/admin/prompt-audit/events/batch-delete",
            post(event_http::batch),
        )
        .route(
            "/api/v1/admin/prompt-audit/events/delete-preview",
            post(delete_filter::preview),
        )
        .route(
            "/api/v1/admin/prompt-audit/events/delete-by-filter",
            post(delete_filter::confirm),
        )
        .route("/api/v1/admin/prompt-audit/config", get(read).put(update))
        .route(
            "/api/v1/admin/prompt-audit/endpoints/probe",
            post(probe::handle),
        )
}
fn invalid(code: &'static str, message: &'static str) -> Fault {
    Fault::ProxyFailure(StatusCode::BAD_REQUEST, code, message)
}

async fn read(State(store): State<Store>, actor: AdminCredential) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let cfg = repo::load(&mut tx).await?;
    let master = super::risk_control::enabled(&mut tx).await?;
    tx.commit().await?;
    Ok(proxies::success(cfg.public(&store, master)))
}
async fn writer(
    db: &mut sqlx::SqliteConnection,
    actor: &AdminCredential,
) -> Result<String, Response> {
    let id = actor
        .actor_on(db, ScopedPermission::FullAccess)
        .await
        .map_err(IntoResponse::into_response)?;
    if crate::admin_compliance::accepted_on(db, &id)
        .await
        .map_err(|_| Fault::Storage.into_response())?
    {
        Ok(id)
    } else {
        Err(crate::admin_compliance::locked())
    }
}
#[derive(Clone)]
pub(crate) struct AuditFields(pub serde_json::Map<String, Value>);
fn audited(mut res: Response, mut fields: Value, success: bool, reason: Option<&str>) -> Response {
    fields["result"] = json!(if success { "success" } else { "failed" });
    if let Some(code) = reason {
        fields["error_code"] = json!(code);
    }
    if let Value::Object(fields) = fields {
        res.extensions_mut().insert(AuditFields(fields));
    }
    res
}
fn failure(error: Fault, fields: Value) -> Response {
    let reason = match &error {
        Fault::ProxyFailure(_, code, _) => Some(*code),
        _ => None,
    };
    audited(error.into_response(), fields, false, reason)
}
// Go decodes null scalar fields as their zero values. Ignore them ahead of typed binding.
fn object(bytes: &[u8]) -> Option<Value> {
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    let obj = value.as_object_mut()?;
    obj.retain(|_, v| !v.is_null());
    for field in ["endpoints", "endpoint"] {
        if let Some(node) = obj.get_mut(field) {
            if let Some(list) = node.as_array_mut() {
                for item in list {
                    if let Some(map) = item.as_object_mut() {
                        map.retain(|_, v| !v.is_null());
                    }
                }
            } else if let Some(map) = node.as_object_mut() {
                map.retain(|_, v| !v.is_null());
            }
        }
    }
    Some(value)
}
async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let id = match writer(&mut tx, &actor).await {
        Ok(id) => id,
        Err(res) => return Ok(res),
    };
    let req = object(&proxies::body_bytes(body)?)
        .and_then(|v| serde_json::from_value::<config::Update>(v).ok());
    let Some(req) = req.filter(|r| r.expected_config_version != 0) else {
        return Ok(failure(
            invalid(
                "prompt_audit_invalid_config_request",
                "提示词审计配置请求无效",
            ),
            json!({}),
        ));
    };
    let mut fields = req.audit_fields();
    let current = repo::load(&mut tx).await?;
    let next = match current.next(&store, req, id) {
        Ok(cfg) => cfg,
        Err(e) => return Ok(failure(e, fields)),
    };
    let master = super::risk_control::enabled(&mut tx).await?;
    repo::save(&mut tx, &next).await?;
    tx.commit().await?;
    store
        .18
        .mode_changed(next.policy.mode(master) == "blocking");
    fields["config_version"] = json!(next.config_version);
    Ok(audited(
        proxies::success(next.public(&store, master)),
        fields,
        true,
        None,
    ))
}
