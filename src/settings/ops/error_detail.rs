mod filter;
mod list;
use super::{
    AdminCredential, Error, IntoResponse, Json, Response, Router, State, StatusCode, Store, Value,
    authorize, get, json,
};
use crate::auth::scoped::ScopedPermission::OpsErrorsRead;
use crate::settings::{cooldown::bad, ok};
use axum::extract::Path;
use chrono::{DateTime, Utc};

pub(super) fn routes() -> Router<Store> {
    list::routes()
        .route("/api/v1/admin/ops/errors/{id}", get(detail))
        .route("/api/v1/admin/ops/request-errors/{id}", get(detail))
        .route("/api/v1/admin/ops/upstream-errors/{id}", get(detail))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    created_us: i64,
    user_id: Option<String>,
    key_id: Option<String>,
    group_id: Option<String>,
    account_id: Option<String>,
    record: String,
    user_email: Option<String>,
    key_name: Option<String>,
    deleted_key: bool,
    group_name: Option<String>,
    account_name: Option<String>,
    resolved: bool,
    resolved_us: Option<i64>,
    resolved_by: Option<String>,
    resolver_email: Option<String>,
}
fn time(us: i64) -> Result<DateTime<Utc>, sqlx::Error> {
    DateTime::from_timestamp_micros(us)
        .ok_or_else(|| sqlx::Error::Protocol("invalid error timestamp".into()))
}
impl Row {
    fn output(self, detailed: bool) -> Result<Value, sqlx::Error> {
        let mut data: Value = serde_json::from_str(&self.record)
            .map_err(|_| sqlx::Error::Protocol("invalid ops error detail".into()))?;
        let obj = data
            .as_object_mut()
            .ok_or_else(|| sqlx::Error::Protocol("invalid ops error record".into()))?;
        let links = json!({"id":self.id,"created_at":time(self.created_us)?,"user_id":self.user_id,"user_email":self.user_email.unwrap_or_default(),
            "api_key_id":self.key_id,"group_id":self.group_id,"group_name":self.group_name.unwrap_or_default(),
            "account_id":self.account_id,"account_name":self.account_name.unwrap_or_default(),"resolved":self.resolved,
            "resolved_at":self.resolved_us.map(time).transpose()?,"resolved_by_user_id":self.resolved_by,"resolved_by_user_name": if detailed {String::new()} else {self.resolver_email.unwrap_or_default()}});
        if let Value::Object(links) = links {
            obj.extend(links);
        }
        if let Some(name) = self.key_name.filter(|n| !n.is_empty()) {
            obj.insert("api_key_name".into(), json!(name));
        }
        if self.deleted_key {
            obj.insert("api_key_deleted".into(), json!(true));
        }
        if obj.get("requested_model").is_none_or(Value::is_null) {
            obj.insert("requested_model".into(), json!(""));
        }
        Ok(data)
    }
}
fn failure(status: StatusCode, reason: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"code":status.as_u16(),"reason":reason,"message":message})),
    )
        .into_response()
}
fn incomplete() -> Response {
    failure(
        StatusCode::SERVICE_UNAVAILABLE,
        "OPS_ERROR_HISTORY_INCOMPLETE",
        "Historical error details have not been imported",
    )
}
async fn absent(db: &mut sqlx::SqliteConnection, id: &str) -> Result<Response, Error> {
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ops_error_identities WHERE id=?)")
            .bind(id)
            .fetch_one(db)
            .await?;
    Ok(if known {
        incomplete()
    } else {
        failure(
            StatusCode::NOT_FOUND,
            "OPS_ERROR_NOT_FOUND",
            "ops error log not found",
        )
    })
}
pub(super) async fn load(
    db: &mut sqlx::SqliteConnection,
    id: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_as::<_, Row>(concat!(
        "SELECT e.record, ",
        include_str!("error_detail/read.sql"),
        " WHERE e.id=?"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?
    .map(|row| row.output(true))
    .transpose()
}
async fn detail(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(r) = authorize(&store, &credential, &mut tx, OpsErrorsRead, false).await? {
        return Ok(r);
    }
    let Some(id) = super::parse_id(&raw) else {
        return Ok(bad("Invalid error id"));
    };
    let response = match load(&mut tx, &id).await {
        Ok(Some(data)) => ok(data).into_response(),
        Ok(None) => absent(&mut tx, &id).await?,
        Err(_) => failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "OPS_ERROR_LOAD_FAILED",
            "Failed to load ops error log",
        ),
    };
    tx.commit().await?;
    Ok(response)
}
