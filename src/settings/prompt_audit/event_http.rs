use super::{Fault, audited, events, failure, invalid, writer};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{Path, RawQuery, State, rejection::BytesRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let query = events::Filter::parse(raw.as_deref().unwrap_or(""))?;
    let page = query.page(&mut tx).await?;
    Ok(proxies::success(page))
}
fn event_id(value: &str) -> Result<String, Fault> {
    Uuid::parse_str(value.trim())
        .map(|v| v.to_string())
        .map_err(|_| invalid("prompt_audit_invalid_event_id", "事件 ID 无效"))
}
pub(super) async fn detail(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let event = events::get(&store, &mut tx, &event_id(&id)?)
        .await?
        .ok_or(Fault::ProxyFailure(
            StatusCode::NOT_FOUND,
            "prompt_audit_event_not_found",
            "提示词审计事件不存在",
        ))?;
    Ok(proxies::success(event))
}

pub(super) async fn delete(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(res) = writer(&mut tx, &actor).await {
        return Ok(res);
    }
    let id = match event_id(&id) {
        Ok(id) => id,
        Err(e) => return Ok(failure(e, json!({}))),
    };
    let fields = json!({"event_id":id});
    delete_ids(tx, vec![id], fields).await
}
#[derive(serde::Deserialize)]
struct Batch {
    ids: Vec<String>,
}
pub(super) async fn batch(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(res) = writer(&mut tx, &actor).await {
        return Ok(res);
    }
    let req = serde_json::from_slice::<Batch>(&proxies::body_bytes(body)?)
        .ok()
        .filter(|v| (1..=500).contains(&v.ids.len()));
    let Some(req) = req else {
        return Ok(failure(
            invalid(
                "prompt_audit_invalid_delete_batch",
                "批量删除必须包含 1-500 个事件 ID",
            ),
            json!({}),
        ));
    };
    let fields = json!({"requested_count":req.ids.len()});
    let ids = match req
        .ids
        .iter()
        .map(|s| event_id(s))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(ids) => ids,
        Err(e) => return Ok(failure(e, fields)),
    };
    delete_ids(tx, ids, fields).await
}
async fn delete_ids(
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    mut ids: Vec<String>,
    mut fields: Value,
) -> Result<Response, Fault> {
    ids.sort_unstable();
    ids.dedup();
    let result = events::remove(&mut tx, &ids).await?;
    tx.commit().await?;
    fields["deleted_jobs"] = json!(result.deleted_jobs);
    fields["deleted_events"] = json!(result.deleted_events);
    Ok(audited(proxies::success(json!(result)), fields, true, None))
}
