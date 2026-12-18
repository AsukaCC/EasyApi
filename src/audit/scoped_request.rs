use crate::Store;
use axum::{
    extract::Request,
    http::{StatusCode, header},
};
use serde_json::{Map, Value, json};
use std::net::IpAddr;

pub(crate) struct KeyRequest {
    method: String,
    path: String,
    client_ip: String,
    agent: String,
    actor: Option<String>,
    extra: Map<String, Value>,
}

impl KeyRequest {
    pub(crate) fn new(req: &Request, client: Option<IpAddr>, credential: &str) -> Self {
        let bounded = |value: &str| {
            let value = value.trim();
            let text = if credential.is_empty() {
                value.to_owned()
            } else {
                value.replace(credential, "***")
            };
            text[..text.floor_char_boundary(text.len().min(512))].to_owned()
        };
        Self {
            method: req.method().to_string(),
            path: bounded(req.uri().path()),
            client_ip: client.map(|ip| ip.to_string()).unwrap_or_default(),
            agent: bounded(
                req.headers()
                    .get(header::USER_AGENT)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default(),
            ),
            actor: None,
            extra: Map::new(),
        }
    }
    pub(crate) fn identify(&mut self, actor: &str, id: &str, name: &str, full_access: bool) {
        self.actor = Some(actor.to_owned());
        self.extra.insert("admin_key_id".into(), json!(id));
        self.extra.insert("admin_key_name".into(), json!(name));
        self.extra.insert("full_access".into(), json!(full_access));
    }
    pub(crate) fn permission_denied(&mut self) {
        self.extra
            .insert("denial_reason".into(), json!("permission_denied"));
    }
    pub(crate) async fn record(self, store: &Store, status: StatusCode) -> Result<(), sqlx::Error> {
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        sqlx::query("INSERT INTO audit_logs(id,created_us,actor_user_id,auth_method,action,method,path,client_ip,user_agent,status_code,extra) VALUES(?,?,?,'admin_api_key','admin.api_key.request',?,?,?,?,?,?)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(now.timestamp_micros()).bind(self.actor)
            .bind(self.method).bind(self.path).bind(self.client_ip).bind(self.agent)
            .bind(i64::from(status.as_u16())).bind(Value::Object(self.extra).to_string())
            .execute(&store.0).await?;
        Ok(())
    }
}
