use super::{DISPATCH, Principal, Transport, catalog::Tool};
use axum::{
    body::{Body, to_bytes},
    extract::{ConnectInfo, MatchedPath, Request},
    http::{HeaderValue, StatusCode},
    middleware::Next,
    response::Response,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{net::SocketAddr, time::Duration};
use tower::ServiceExt;

pub(super) async fn guard(path: MatchedPath, req: Request, next: Next) -> Response {
    let ok = DISPATCH
        .try_with(|(p, tool)| {
            tool.allowed(p)
                && tool.method == req.method().as_str()
                && tool.path.replace(":id", "{id}") == path.as_str()
        })
        .unwrap_or(false);
    if !ok {
        return super::error(
            StatusCode::FORBIDDEN,
            "MCP_FORBIDDEN",
            "MCP operation is not allowed",
        );
    }
    next.run(req).await
}
pub(super) struct Metadata {
    pub peer: Option<SocketAddr>,
    pub agent: Option<HeaderValue>,
}
pub(super) fn tool_error(text: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":text}]})
}
fn redact(value: &mut Value, reveal: bool, path: &str) {
    match value {
        Value::Object(fields) => fields.retain(|key, child| {
            let child_path = format!("{path}/{key}");
            let lower = key.to_ascii_lowercase();
            if lower == "key" && !(reveal && child_path == "/data/key")
                || matches!(
                    lower.as_str(),
                    "credentials"
                        | "password_hash"
                        | "session_token"
                        | "client_secret"
                        | "secret"
                        | "totp_secret"
                        | "totp_secret_encrypted"
                        | "login_username"
                        | "login_password"
                        | "login_totp_secret"
                        | "access_token"
                        | "refresh_token"
                        | "id_token"
                        | "agent_private_key"
                        | "api_key"
                        | "session_key"
                        | "cookie"
                        | "password"
                        | "sso_token"
                        | "sso"
                        | "sso-rw"
                        | "cleartextpassword"
                        | "aws_secret_access_key"
                        | "aws_session_token"
                        | "service_account_json"
                        | "service_account"
                        | "private_key"
                        | "proxy_key"
                )
            {
                return false;
            }
            redact(child, reveal, &child_path);
            true
        }),
        Value::Array(items) => {
            for item in items {
                redact(item, false, path);
            }
        }
        _ => {}
    }
}
pub(super) async fn call(
    t: &Transport,
    principal: Principal,
    tool: &'static Tool,
    args: &Value,
    meta: Metadata,
) -> Value {
    if !tool.allowed(&principal) {
        return tool_error("MCP operation is not allowed");
    }
    let mut path = tool.path.clone();
    if path.contains(":id") {
        let Some(id) = args["id"]
            .as_str()
            .filter(|s| uuid::Uuid::parse_str(s).is_ok())
        else {
            return tool_error("id must be a UUID");
        };
        path = path.replace(":id", id);
    }
    if let Some(query) = args["query"].as_object() {
        let mut form = form_urlencoded::Serializer::new(String::new());
        for (key, val) in query {
            let text = match val {
                Value::String(v) => v.clone(),
                Value::Number(n) => match n.as_i64() {
                    Some(v) => v.to_string(),
                    None => match n.as_u64() {
                        Some(v) => v.to_string(),
                        None => n.as_f64().unwrap_or_default().to_string(),
                    },
                },
                v => v.to_string(),
            };
            form.append_pair(key, &text);
        }
        let query = form.finish();
        if !query.is_empty() {
            path.push('?');
            path.push_str(&query);
        }
    }
    let mut req = Request::builder()
        .method(tool.method.as_str())
        .uri(path)
        .header("content-type", "application/json");
    if let Some(agent) = &meta.agent {
        req = req.header("user-agent", agent);
    }
    if let Some(key) = args["idempotency_key"].as_str() {
        let digest = Sha256::digest(format!("{}:{key}", principal.grant_id));
        req = req.header("idempotency-key", format!("mcp-{digest:x}"));
    }
    let Ok(mut req) = req.body(
        args.get("body")
            .map_or_else(Body::empty, |v| Body::from(v.to_string())),
    ) else {
        return tool_error("Cannot encode management request");
    };
    if let Some(addr) = meta.peer {
        req.extensions_mut().insert(ConnectInfo(addr));
    }
    const LIMIT: usize = 2 << 20;
    let operation = async {
        let res = DISPATCH
            .scope((principal.clone(), tool), t.management.clone().oneshot(req))
            .await
            .expect("in-process router");
        let status = res.status();
        let body = to_bytes(res.into_body(), LIMIT)
            .await
            .map_err(|_| "Result exceeds 2 MiB; narrow the query or reduce page_size")?;
        let mut result: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                return Ok((
                    status,
                    tool_error(&format!(
                        "Management API returned HTTP {} without a JSON result",
                        status.as_u16()
                    )),
                ));
            }
        };
        redact(
            &mut result,
            tool.reveal_created_key && status.is_success(),
            "",
        );
        let text = json!({"http_status":status.as_u16(),"result":result}).to_string();
        if text.len() > LIMIT {
            return Err("Result exceeds 2 MiB; narrow the query or reduce page_size");
        }
        let mut out = json!({"content":[{"type":"text","text":text}]});
        if !status.is_success() {
            out["isError"] = true.into();
        }
        Ok((status, out))
    };
    let (status, result) = match tokio::time::timeout(Duration::from_secs(30), operation).await {
        Ok(Ok(pair)) => pair,
        Ok(Err(msg)) => (StatusCode::BAD_GATEWAY, tool_error(msg)),
        Err(_) => (
            StatusCode::GATEWAY_TIMEOUT,
            tool_error(
                "MCP operation was cancelled or timed out; check current state before retrying a write",
            ),
        ),
    };
    if audit(t, &principal, tool, &meta, status).await.is_err() {
        t.store
            .log_warning("mcp", "Could not record management tool audit");
    }
    result
}
async fn audit(
    t: &Transport,
    p: &Principal,
    tool: &Tool,
    meta: &Metadata,
    status: StatusCode,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO audit_logs(id,created_us,actor_user_id,actor_email,actor_role,auth_method,action,method,path,client_ip,user_agent,status_code,extra)
    VALUES(?,?,?,?,?,'mcp_oauth',?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(super::super::now_us()).bind(&p.owner).bind(&p.email).bind(&p.role)
        .bind(&tool.name).bind(&tool.method).bind(&tool.path).bind(meta.peer.map(|a|a.ip().to_string()).unwrap_or_default())
        .bind(meta.agent.as_ref().and_then(|v|v.to_str().ok()).unwrap_or("").chars().take(512).collect::<String>())
        .bind(i64::from(status.as_u16())).bind(json!({"mcp_tool":tool.name,"mcp_grant_id":p.grant_id}).to_string()).execute(&t.store.0).await?;
    Ok(())
}
