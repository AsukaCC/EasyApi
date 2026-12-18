mod input;
mod repo;
#[cfg(test)]
mod tests;

use super::{
    AdminCredential, Error, IntoResponse, Json, JsonRejection, Response, Router, State, StatusCode,
    Store, Value, get, json,
};
use crate::auth::scoped::ScopedPermission::{OpsAlertsRead, OpsAlertsWrite};
use crate::settings::{cooldown::bad, ok};
use axum::{extract::Path, routing::put};

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/ops/alert-rules", get(list).post(create))
        .route(
            "/api/v1/admin/ops/alert-rules/{id}",
            put(update).delete(delete),
        )
}
fn missing() -> Response {
    (StatusCode::NOT_FOUND,Json(json!({"code":404,"reason":"OPS_ALERT_RULE_NOT_FOUND","message":"alert rule not found"}))).into_response()
}
async fn list(State(store): State<Store>, credential: AdminCredential) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) =
        super::authorize(&store, &credential, &mut tx, OpsAlertsRead, false).await?
    {
        return Ok(response);
    }
    let rules = repo::list(&mut tx).await?;
    tx.commit().await?;
    Ok(ok(rules).into_response())
}
type Body = Result<Json<Value>, JsonRejection>;
async fn create(
    State(store): State<Store>,
    credential: AdminCredential,
    body: Body,
) -> Result<Response, Error> {
    save(store, credential, None, body).await
}
async fn update(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(id): Path<String>,
    body: Body,
) -> Result<Response, Error> {
    save(store, credential, Some(id), body).await
}
async fn save(
    store: Store,
    credential: AdminCredential,
    id: Option<String>,
    body: Body,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) =
        super::authorize(&store, &credential, &mut tx, OpsAlertsWrite, true).await?
    {
        return Ok(response);
    }
    let id = match id {
        Some(raw) => match super::parse_id(&raw) {
            Some(id) => Some(id),
            None => return Ok(bad("Invalid rule ID")),
        },
        None => None,
    };
    let Ok(Json(raw)) = body else {
        return Ok(bad("Invalid request body"));
    };
    let input = match input::Rule::parse(raw) {
        Ok(rule) => rule,
        Err(message) => return Ok(bad(&message)),
    };
    let saved = match repo::save(&mut tx, id, input).await {
        Ok(Some(saved)) => saved,
        Ok(None) => return Ok(missing()),
        Err(sqlx::Error::Database(_)) => return Ok(super::internal()),
        Err(err) => return Err(err.into()),
    };
    tx.commit().await?;
    Ok(ok(saved).into_response())
}
async fn delete(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(id): Path<String>,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) =
        super::authorize(&store, &credential, &mut tx, OpsAlertsWrite, true).await?
    {
        return Ok(response);
    }
    let Some(id) = super::parse_id(&id) else {
        return Ok(bad("Invalid rule ID"));
    };
    if !repo::delete(&mut tx, id).await? {
        return Ok(missing());
    }
    tx.commit().await?;
    Ok(ok(json!({"deleted":true})).into_response())
}
