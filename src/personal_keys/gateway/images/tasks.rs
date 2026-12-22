//! Asynchronous image API jobs. The queue and ownership survive process restarts.
//! Only signed requests or explicitly published image outputs leave the service.
#[cfg(feature = "legacy-postgres")]
mod legacy;
mod record;
mod streaming;
mod worker;
use super::super::ingress::ModerationPrincipal;
use super::*;
use crate::{personal_keys::crypto, settings::object_storage::Artifacts};
use axum::{
    Json, Router,
    body::Bytes,
    extract::Path,
    http::{HeaderValue, Method, StatusCode},
    routing::{get, post},
};
use record::{Task, domain};
use serde_json::json;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
};
use tokio::sync::Notify;
pub(in crate::personal_keys::gateway) use worker::start;

#[derive(Clone)]
pub(super) struct SubmittedPlatform(pub String);

#[derive(Default)]
pub(in crate::personal_keys::gateway) struct Queue {
    wake: Notify,
    detached: Mutex<HashMap<String, Bytes>>,
}
impl Queue {
    fn cached(&self, key: &str) -> Option<Bytes> {
        self.detached.lock().ok()?.get(key).cloned()
    }
    fn forget(&self, key: &str) {
        if let Ok(mut map) = self.detached.lock() {
            map.remove(key);
        }
    }
    fn retain(&self, key: &str, body: Bytes, limit: usize) -> Result<()> {
        let mut map = self.detached.lock().map_err(|_| offline())?;
        if map.len() >= 128
            || map
                .values()
                .fold(body.len(), |sum, b| sum.saturating_add(b.len()))
                > limit
        {
            return Err(offline());
        }
        map.insert(key.into(), body);
        Ok(())
    }
}

pub(in crate::personal_keys::gateway) fn routes(mut routes: Router<Gateway>) -> Router<Gateway> {
    for prefix in ["/v1/images", "/images"] {
        for endpoint in ["generations", "edits"] {
            routes = routes.route(&format!("{prefix}/{endpoint}/async"), post(submit));
        }
        routes = routes
            .route(
                &format!("{prefix}/tasks/{{id}}"),
                get(existing).delete(existing),
            )
            .route(&format!("{prefix}/tasks/{{id}}/retry"), post(existing));
    }
    routes
}
fn offline() -> Error {
    Error::new(
        503,
        "IMAGE_TASK_UNAVAILABLE",
        "image task storage is unavailable",
    )
}
fn missing() -> Error {
    Error::new(404, "IMAGE_TASK_NOT_FOUND", "image task not found")
}
fn not_retryable() -> Error {
    Error::new(
        409,
        "IMAGE_TASK_NOT_RETRYABLE",
        "image generation task cannot be retried in its current state",
    )
}
fn render(result: Result<Response>) -> Response {
    let mut response = match result {
        Ok(r) => r,
        Err(e)
            if e.1.starts_with("IMAGE_TASK_")
                || matches!(
                    e.1,
                    "invalid_request_error" | "permission_error" | "not_found_error"
                ) =>
        {
            (
                StatusCode::from_u16(e.0).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                Json(json!({"error":{"type":e.1,"code":e.1,"message":e.2}})),
            )
                .into_response()
        }
        Err(e) => super::super::responses_ws::http::reply(e),
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
fn poll_url(path: &str, id: &str) -> String {
    let base = if path.starts_with("/v1/") {
        "/v1/images"
    } else {
        "/images"
    };
    format!("{base}/tasks/{id}")
}
fn accepted(doc: Value, url: &str) -> Result<Response> {
    let mut r = (StatusCode::ACCEPTED, Json(doc)).into_response();
    r.headers_mut()
        .insert(header::LOCATION, url.parse().map_err(|_| offline())?);
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("3"));
    Ok(r)
}
struct Owner {
    user: String,
    key: String,
}
impl From<&super::super::usage::Record> for Owner {
    fn from(row: &super::super::usage::Record) -> Self {
        Self {
            user: row.user_id.clone(),
            key: row.id.clone(),
        }
    }
}
async fn storage(g: &Gateway) -> Result<Artifacts> {
    Artifacts::current(&g.store)
        .await
        .map_err(|_| offline())?
        .ok_or_else(|| Error::new(404, "not_found_error", "async image tasks are not enabled"))
}
fn mime(parts: &axum::http::request::Parts) -> &str {
    parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}
async fn validate(
    g: &Gateway,
    principal: &ModerationPrincipal,
    platform: &str,
    endpoint: &str,
    mime: &str,
    bytes: &Bytes,
) -> Result<()> {
    if bytes.is_empty() {
        return Err(invalid("Request body is empty"));
    }
    const STREAMING: &str = "streaming image requests cannot be submitted as asynchronous tasks";
    if streaming::requested(mime, bytes) {
        return Err(invalid(STREAMING));
    }
    let endpoint = if endpoint == "edits" {
        Endpoint::Edits
    } else {
        Endpoint::Generations
    };
    let parsed = if platform == "grok" {
        ImageRequest::read_grok(endpoint, mime, bytes.clone()).await
    } else {
        ImageRequest::read(endpoint, mime, bytes.clone()).await
    }
    .map_err(|m| invalid(&m))?;
    if parsed.stream {
        return Err(invalid(STREAMING));
    }
    principal
        .check(
            g,
            endpoint.path(),
            &parsed.model,
            crate::settings::risk_control::Body::Images(&parsed),
        )
        .await
}
async fn store_body(
    g: &Gateway,
    storage: &Artifacts,
    owner: &Owner,
    id: &str,
    key: &str,
    body: &Bytes,
) -> Result<()> {
    let data = crypto::seal_bytes(
        &g.store.1,
        &domain(&owner.user, &owner.key, id, "request"),
        body,
    )
    .map_err(|_| offline())?;
    if storage
        .put(key, "application/octet-stream", data.into())
        .await
        .is_err()
    {
        // The server may have stored the bytes before its acknowledgement was lost.
        // Each attempt uses a fresh key, so this cannot remove another generation.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), storage.delete(key)).await;
        return Err(offline());
    }
    Ok(())
}
async fn remove_body(g: &Gateway, storage: Option<&Artifacts>, key: &str) {
    if key.is_empty() {
        return;
    }
    g.image_tasks.forget(key);
    if let Some(storage) = storage {
        let _ = storage.delete(key).await;
    }
}
async fn submit(State(g): State<Gateway>, req: Request) -> Response {
    render(create(&g, req).await)
}
async fn create(g: &Gateway, req: Request) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let (_, peer, auth) = g.authenticate(&parts, !g.store.8.simple_mode, None).await?;
    let owner = Owner::from(&auth.row);
    let principal = ModerationPrincipal::from(&auth.row);
    let allowed = auth.row.allows_images;
    auth.finish(g).await?;
    let storage = storage(g).await?;
    if !matches!(principal.provider.as_str(), "grok" | "openai") {
        return Err(platform_error());
    }
    if !allowed {
        return Err(super::super::responses_ws::image_intent::denied());
    }
    let _permit = g.openai
        .dispatch
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| offline())?;
    let endpoint = if parts.uri.path().ends_with("/edits/async") {
        "edits"
    } else {
        "generations"
    };
    let bytes = read_body(g, body).await?;
    validate(
        g,
        &principal,
        &principal.provider,
        endpoint,
        mime(&parts),
        &bytes,
    )
    .await?;
    let id = format!("imgtask_{}", uuid::Uuid::new_v4().simple());
    let key = format!("image-tasks/{id}/request");
    let detached = store_body(g, &storage, &owner, &id, &key, &bytes)
        .await
        .is_err();
    if detached {
        g.image_tasks
            .retain(&key, bytes, g.store.8.max_body_size.unwrap_or(256 << 20))?;
    }
    let payload = record::Payload {
        key: &key,
        content_type: mime(&parts),
        detached,
        peer,
    };
    let times = record::insert(g, &owner, &id, &principal.provider, endpoint, &payload).await;
    let Ok((created, expires)) = times else {
        remove_body(g, Some(&storage), &key).await;
        return Err(offline());
    };
    g.image_tasks.wake.notify_one();
    let url = poll_url(parts.uri.path(), &id);
    accepted(
        json!({"id":id,"task_id":id,"object":"image.generation.task","status":if detached{"processing"}else{"queued"},"poll_url":url,"created_at":created,"expires_at":expires}),
        &url,
    )
}
async fn existing(State(g): State<Gateway>, Path(id): Path<String>, req: Request) -> Response {
    render(manage(&g, &id, req).await)
}
async fn manage(g: &Gateway, id: &str, req: Request) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let (_, peer, auth) = g
        .authenticate(
            &parts,
            !g.store.8.simple_mode && parts.method == Method::POST,
            None,
        )
        .await?;
    let owner = Owner::from(&auth.row);
    let principal = ModerationPrincipal::from(&auth.row);
    auth.finish(g).await?;
    let task = Task::owned(g, &owner, id).await?;
    if parts.method == Method::GET {
        let mut r = Json(task.public(g)?).into_response();
        if task.active() {
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("3"));
        }
        return Ok(r);
    }
    if parts.method == Method::DELETE {
        if task.active() {
            let changed = task.cancel(g).await?;
            return Ok(Json(changed.public(g)?).into_response());
        }
        task.delete(g).await?;
        let storage = Artifacts::current(&g.store).await.ok().flatten();
        remove_body(g, storage.as_ref(), &task.payload_key).await;
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if !matches!(task.status.as_str(), "failed" | "canceled") {
        return Err(not_retryable());
    }
    if task.legacy_endpoint_absent || task.platform.is_empty() {
        return Err(offline());
    }
    let storage = Artifacts::current(&g.store).await.map_err(|_| offline())?;
    let _permit = g.openai
        .dispatch
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| offline())?;
    let replacement = read_body(g, body)
        .await
        .map_err(|_| invalid("Failed to read retry request body"))?;
    let mut new_key = None;
    let mut content_type = task.content_type.as_str();
    let mut detached = task.detached || storage.is_none();
    if task.body(g, storage.as_ref()).await.is_err() {
        if replacement.is_empty() {
            return Err(offline());
        }
        content_type = mime(&parts);
        validate(
            g,
            &principal,
            &task.platform,
            &task.endpoint,
            content_type,
            &replacement,
        )
        .await?;
        let key = format!("image-tasks/{id}/{}", uuid::Uuid::new_v4().simple());
        if let Some(storage) = storage
            .as_ref()
            .filter(|_| !task.detached && !task.payload_key.is_empty())
        {
            store_body(g, storage, &owner, id, &key, &replacement).await?;
            detached = false;
        } else {
            g.image_tasks.retain(
                &key,
                replacement,
                g.store.8.max_body_size.unwrap_or(256 << 20),
            )?;
            detached = true;
        }
        new_key = Some(key);
    }
    let payload = record::Payload {
        key: new_key.as_ref().unwrap_or(&task.payload_key),
        content_type,
        detached,
        peer,
    };
    let changed = task.retry(g, &payload).await;
    if let Some(new_key) = new_key {
        let unused = if matches!(changed, Ok(Some(_))) {
            &task.payload_key
        } else {
            &new_key
        };
        remove_body(g, storage.as_ref(), unused).await;
    }
    let changed = changed?.ok_or_else(not_retryable)?;
    g.image_tasks.wake.notify_one();
    // The retry acknowledgement describes the reset. Detached workers are processing on the next poll.
    let mut queued = changed.public(g)?;
    queued["status"] = "queued".into();
    accepted(queued, &poll_url(parts.uri.path(), id))
}
