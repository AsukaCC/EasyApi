use super::{
    AdminCredential, Error, IntoResponse, Json, Response, Router, State, StatusCode, Store, Value,
    authorize, jobs::now_us, json,
};
use crate::auth::scoped::ScopedPermission::OpsErrorsResolve;
use crate::settings::{cooldown::bad, ok};
use axum::{extract::Path, routing::put};

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/ops/errors/{id}/resolve", put(resolve))
        .route(
            "/api/v1/admin/ops/request-errors/{id}/resolve",
            put(resolve),
        )
        .route(
            "/api/v1/admin/ops/upstream-errors/{id}/resolve",
            put(resolve),
        )
}

async fn save(
    db: &mut sqlx::SqliteConnection,
    id: &str,
    resolved: bool,
    actor: &str,
) -> Result<bool, sqlx::Error> {
    let affected = sqlx::query("INSERT INTO ops_error_resolutions(id,resolved,resolved_us,resolved_by)
        SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM ops_error_identities WHERE id=?1)
        ON CONFLICT(id) DO UPDATE SET resolved=excluded.resolved,resolved_us=excluded.resolved_us,resolved_by=excluded.resolved_by")
        .bind(id).bind(resolved).bind(resolved.then(now_us)).bind(actor).execute(db).await?.rows_affected();
    Ok(affected != 0)
}

async fn resolve(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw): Path<String>,
    body: axum::body::Bytes,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = match authorize(&store, &credential, &mut tx, OpsErrorsResolve, true).await? {
        Ok(actor) => actor,
        Err(response) => return Ok(response),
    };
    let Some(id) = super::parse_id(&raw) else {
        return Ok(bad("Invalid error id"));
    };
    // Go binds a missing or null boolean (and a null request object) as false.
    let resolved = match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Null) => false,
        Ok(Value::Object(fields)) => {
            match fields
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("resolved"))
                .map(|(_, v)| v)
            {
                None | Some(Value::Null) => false,
                Some(Value::Bool(v)) => *v,
                _ => return Ok(bad("Invalid request: resolved must be a boolean")),
            }
        }
        _ => return Ok(bad("Invalid request: expected a JSON object")),
    };
    if !save(&mut tx, &id, resolved, &actor).await? {
        return Ok((StatusCode::NOT_FOUND, Json(json!({"code":404,"reason":"OPS_ERROR_NOT_FOUND","message":"ops error log not found"}))).into_response());
    }
    tx.commit().await?;
    Ok(ok(json!({"ok":true})).into_response())
}
