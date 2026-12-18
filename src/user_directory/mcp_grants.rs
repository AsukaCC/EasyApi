use super::{Error, Result, success};
use crate::Store;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use sqlx::{FromRow, SqliteConnection};

#[derive(FromRow)]
struct Grant {
    id: String,
    client_id: String,
    client_name: String,
    scope: String,
    read_only: bool,
    created_at_us: i64,
    expires_at_us: i64,
    last_used_at_us: Option<i64>,
    revoked_at_us: Option<i64>,
    token_version: i64,
}

fn stamp(us: i64) -> Result<String> {
    let time = DateTime::<Utc>::from_timestamp_micros(us).ok_or(Error::Data)?;
    let base = time.format("%Y-%m-%dT%H:%M:%S").to_string();
    let fraction = format!("{:06}", time.timestamp_subsec_micros());
    let digits = fraction.trim_end_matches('0');
    Ok(if digits.is_empty() {
        format!("{base}Z")
    } else {
        format!("{base}.{digits}Z")
    })
}
async fn directory(db: &mut SqliteConnection, owner: &str, role: &str) -> Result<Vec<Value>> {
    let (email, hash, version): (String, String, i64) =
        sqlx::query_as("SELECT email,password_hash,token_version FROM users WHERE id=?")
            .bind(owner)
            .fetch_one(&mut *db)
            .await?;
    let fingerprint = crate::auth::mcp::fingerprint(&email, &hash, version);
    let grants:Vec<Grant>=sqlx::query_as("SELECT id,client_id,client_name,scope,read_only,created_at_us,expires_at_us,last_used_at_us,revoked_at_us,token_version FROM mcp_oauth_grants WHERE user_id=? ORDER BY created_at_us DESC,id").bind(owner).fetch_all(db).await?;
    grants.into_iter().map(|g| Ok(json!({
        "id":g.id,"client_id":g.client_id,"client_name":g.client_name,"scope":g.scope,"read_only":g.read_only,
        "created_at":stamp(g.created_at_us)?,"expires_at":stamp(g.expires_at_us)?,
        "last_used_at":g.last_used_at_us.map(stamp).transpose()?,"revoked_at":g.revoked_at_us.map(stamp).transpose()?,
        "invalidated":g.token_version!=fingerprint || (g.scope=="admin" && role!="admin")
    }))).collect()
}
fn response(data: Value) -> Response {
    let mut res = success(data);
    res.headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    res
}
pub(super) async fn connection(
    State(store): State<Store>,
    resource: Option<Extension<crate::McpResource>>,
    headers: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    store.panel_owner_on(&mut tx, &headers).await?;
    let (status, body) = match resource {
        Some(Extension(resource)) => (
            axum::http::StatusCode::OK,
            super::success_payload(json!({"resource":resource.url()})),
        ),
        None => (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            json!({"code":503,"message":crate::mcp_config::DISABLED}),
        ),
    };
    Ok((
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::PRAGMA, "no-cache"),
        ],
        Json(body),
    )
        .into_response())
}
pub(super) async fn list(State(store): State<Store>, h: HeaderMap) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let (owner, role) = store.panel_owner_role_on(&mut tx, &h).await?;
    Ok(response(Value::Array(
        directory(&mut tx, &owner, &role).await?,
    )))
}
async fn revoke_owned(db: &mut SqliteConnection, owner: &str, id: &str) -> Result<()> {
    let now: DateTime<Utc> = std::time::SystemTime::now().into();
    let count=sqlx::query("UPDATE mcp_oauth_grants SET revoked_at_us=coalesce(revoked_at_us,?) WHERE user_id=? AND id=?").bind(now.timestamp_micros()).bind(owner).bind(id).execute(db).await?.rows_affected();
    if count == 0 {
        return Err(Error::McpGrantNotFound);
    }
    Ok(())
}
pub(super) async fn revoke(
    State(store): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = store.panel_owner_on(&mut tx, &h).await?;
    revoke_owned(&mut tx, &owner, &id).await?;
    tx.commit().await?;
    Ok(response(json!({"revoked":true})))
}
