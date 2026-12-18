use crate::{
    Store,
    admin_compliance::{ReportedIp, accepted_on},
    auth::{Admin, Claims, Error},
};
use axum::{
    Json,
    extract::{FromRequestParts, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub(super) struct Input {
    totp_code: String,
}

struct Trace {
    masked: String,
    ip: String,
    agent: String,
    request_id: String,
}

impl Store {
    async fn clear_audit(
        &self,
        claims: &Claims,
        code: &str,
        trace: Trace,
    ) -> Result<Option<u64>, Error> {
        let tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let (mut tx, id, email) = self.verify_admin_factor(tx, claims, code).await?;
        if !accepted_on(&mut tx, &id).await? {
            return Ok(None);
        }
        let deleted = sqlx::query("DELETE FROM audit_logs")
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        sqlx::query("INSERT INTO audit_logs(id,created_us,actor_user_id,actor_email,actor_role,auth_method,credential_masked,action,method,path,client_ip,user_agent,request_id,status_code,extra) VALUES(?,?,?,?,'admin','jwt',?,'admin.audit_log.clear','POST','/api/v1/admin/audit-logs/clear',?,?,?,200,?)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(now).bind(id).bind(email)
            .bind(trace.masked).bind(trace.ip).bind(trace.agent).bind(trace.request_id)
            .bind(json!({"deleted_rows":deleted}).to_string()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(deleted))
    }
}

pub(super) struct ClearAdmin;
impl FromRequestParts<Store> for ClearAdmin {
    type Rejection = Response;
    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        store: &Store,
    ) -> Result<Self, Response> {
        if parts
            .extensions
            .get::<crate::auth::scoped::KeyCredential>()
            .is_some()
            || parts
                .headers
                .get("x-api-key")
                .is_some_and(|h| !h.is_empty())
        {
            return Err((StatusCode::FORBIDDEN,Json(json!({"code":403,
                "reason":"STEP_UP_ADMIN_API_KEY_FORBIDDEN",
                "message":"Machine credentials cannot clear audit logs; a two-factor verified admin session is required"}))).into_response());
        }
        Admin::from_request_parts(parts, store)
            .await
            .map_err(IntoResponse::into_response)?;
        Ok(Self)
    }
}

pub(super) async fn clear(
    _: ClearAdmin,
    State(store): State<Store>,
    ReportedIp(ip): ReportedIp,
    headers: HeaderMap,
    input: Result<Json<Input>, JsonRejection>,
) -> Result<Response, Error> {
    let Some(Json(input)) = input.ok().filter(|v| !v.totp_code.is_empty()) else {
        return Ok((StatusCode::BAD_REQUEST,Json(json!({"code":400,"message":"TOTP code is required to clear audit logs","reason":"TOTP_CODE_REQUIRED"}))).into_response());
    };
    let claims = store.jwt_admin_claims(&headers)?;
    let value = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim()
    };
    let masked = super::key_lifecycle::masked_jwt(&headers);
    let agent = value(header::USER_AGENT.as_str());
    let request_id = value("x-request-id");
    let trace = Trace {
        masked,
        ip: ip.map(|ip| ip.to_string()).unwrap_or_default(),
        agent: agent.chars().take(512).collect(),
        request_id: if request_id.len() <= 64 {
            request_id.to_owned()
        } else {
            String::new()
        },
    };
    match store
        .clear_audit(&claims, input.totp_code.trim(), trace)
        .await?
    {
        Some(deleted) => Ok(super::ok(json!({"deleted":deleted})).into_response()),
        None => Ok(crate::admin_compliance::locked()),
    }
}
