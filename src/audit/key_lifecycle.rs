use crate::{Store, auth::Subject};
use axum::{
    extract::Request,
    http::{HeaderMap, Method},
    response::Response,
};
use serde_json::{Map, Value, json};
use std::{net::IpAddr, time::Instant};

#[derive(Clone)]
pub(crate) struct KeyChange {
    pub id: String,
    pub full_access: bool,
    pub previous: Option<bool>,
}

pub(crate) struct Event {
    action: &'static str,
    path: String,
    method: Method,
    params: Option<String>,
    query: Option<String>,
    body: String,
    masked: String,
    agent: String,
    request_id: String,
    start: Instant,
}
pub(crate) fn masked_jwt(headers: &HeaderMap) -> String {
    let Some((scheme, token)) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().split_once(' '))
    else {
        return String::new();
    };
    let token = token.trim();
    masked(scheme, token)
}

fn masked(scheme: &str, token: &str) -> String {
    if token.len() > 14 {
        let b = token.as_bytes();
        format!(
            "{scheme} {}****{}",
            String::from_utf8_lossy(&b[..6]),
            String::from_utf8_lossy(&b[b.len() - 4..])
        )
    } else {
        format!("{scheme} ****")
    }
}
// File imports can put credentials under arbitrary extension fields. Audit only
// the operation and its outcome, without reading the backup or its selectors.
fn is_backup_transfer(action: &str) -> bool {
    matches!(
        action,
        "admin.accounts.export"
            | "admin.accounts.import"
            | "admin.accounts.data.preflight.create"
            | "admin.proxies.export"
            | "admin.proxies.data.create"
    )
}

impl Event {
    pub(crate) fn new(req: &Request, path: &str) -> Option<Self> {
        const KEYS: &str = "/api/v1/admin/settings/admin-api-keys";
        const GLOBAL: &str = "/api/v1/admin/settings/admin-api-key";
        const PROMOS: &str = "/api/v1/admin/promo-codes";
        const USERS: &str = "/api/v1/admin/users";
        const ACCOUNTS: &str = "/api/v1/admin/accounts";
        const PROXIES: &str = "/api/v1/admin/proxies";
        const BACKUPS: &str = "/api/v1/admin/backups";
        const PANEL_RATE_LIMIT: &str = "/api/v1/admin/settings/panel-rate-limit";
        let root = [
            KEYS,
            GLOBAL,
            PROMOS,
            ACCOUNTS,
            PROXIES,
            USERS,
            PANEL_RATE_LIMIT,
            BACKUPS,
            crate::affiliates::PREVIEW,
            crate::affiliates::BACKFILL,
        ]
        .into_iter()
        .find(|root| path.starts_with(root))?;
        let action = match (root, req.method(), path.strip_prefix(root)?) {
            (ACCOUNTS, &Method::POST, "/batch-logout") => "admin.accounts.batch_logout",
            (ACCOUNTS, &Method::POST, "/monitor") => "admin.accounts.inspect",
            (ACCOUNTS, &Method::PUT, "/monitor") => "admin.accounts.monitor.update",
            (ACCOUNTS, &Method::POST, "/{id}/archive")
            | (ACCOUNTS, &Method::DELETE, "/{id}") => "admin.accounts.archive",
            (ACCOUNTS, &Method::POST, "/batch-archive" | "/batch-delete") => "admin.accounts.batch_archive",
            (ACCOUNTS, &Method::POST, "/archive/{id}/restore") => "admin.accounts.restore",
            (ACCOUNTS, &Method::DELETE, "/archive/{id}") => "admin.accounts.purge",
            (ACCOUNTS, &Method::GET, "/data") => "admin.accounts.export",
            (ACCOUNTS, &Method::POST, "/data") => "admin.accounts.import",
            (ACCOUNTS, &Method::POST, "/data/preflight") => "admin.accounts.data.preflight.create",
            (PROXIES, &Method::GET, "/data") => "admin.proxies.export",
            (PROXIES, &Method::POST, "/data") => "admin.proxies.data.create",
            (ACCOUNTS, &Method::GET, "/{id}/login-credentials") => {
                "admin.accounts.login_credentials.read"
            }
            (USERS, &Method::POST, "/{id}/auth-identities") => "admin.users.auth_identities.create",
            (BACKUPS, &Method::PUT, "/schedule") => "admin.backups.schedule.update",
            (BACKUPS, &Method::POST, "/{id}/restore") => "admin.backups.restore",
            (BACKUPS, &Method::POST, "") => "admin.backups.create",
            (BACKUPS, &Method::DELETE, "/{id}") => "admin.backups.delete",
            (BACKUPS, &Method::GET, "/{id}/download-url") => "admin.backups.download",
            (BACKUPS, &Method::GET, "/s3-config") => "admin.backups.s3_config.read",
            (BACKUPS, &Method::PUT, "/s3-config") => "admin.backups.s3_config.update",
            (BACKUPS, &Method::POST, "/s3-config/test") => "admin.backups.s3_config.test.create",
            (BACKUPS, &Method::PUT, "/image-storage") => "admin.backups.image_storage.update",
            (BACKUPS, &Method::POST, "/image-storage/test") => {
                "admin.backups.image_storage.test.create"
            }
            (GLOBAL, &Method::GET, "") => "admin.admin_api_key.read",
            (GLOBAL, &Method::DELETE, "") => "admin.admin_api_key.delete",
            (GLOBAL, &Method::POST, "/regenerate") => "admin.admin_api_key.regenerate",
            (KEYS, &Method::POST, "") => "admin.settings.admin_api_keys.create",
            (KEYS, &Method::PUT, "/{id}") => "admin.settings.admin_api_keys.update",
            (KEYS, &Method::POST, "/{id}/rotate") => "admin.settings.admin_api_keys.rotate.create",
            (KEYS, &Method::DELETE, "/{id}") => "admin.settings.admin_api_keys.delete",
            (KEYS, &Method::DELETE, "/{id}/record") => {
                "admin.settings.admin_api_keys.record.delete"
            }
            (PROMOS, &Method::POST, "") => "admin.promo_codes.create",
            (PROMOS, &Method::PUT, "/{id}") => "admin.promo_codes.update",
            (PROMOS, &Method::DELETE, "/{id}") => "admin.promo_codes.delete",
            (PANEL_RATE_LIMIT, &Method::PUT, "") => "admin.settings.panel_rate_limit.update",
            (crate::affiliates::BACKFILL, &Method::POST, "") => {
                "admin.affiliates.reward_backfill.start"
            }
            (crate::affiliates::PREVIEW, &Method::GET, "") => {
                "admin.affiliates.reward_backfill.preview"
            }
            _ => return None,
        };
        let params = req
            .uri()
            .path()
            .strip_prefix(root)?
            .trim_start_matches('/')
            .split('/')
            .next()
            .filter(|id| match root {
                BACKUPS => id.len() == 8 && id.bytes().all(|c| c.is_ascii_hexdigit()),
                PROMOS | ACCOUNTS | USERS => uuid::Uuid::parse_str(id).is_ok(),
                _ => id.len() == 24 && id.bytes().all(|c| c.is_ascii_hexdigit()),
            })
            .map(str::to_owned);
        let header = |k: &str| {
            req.headers()
                .get(k)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .trim()
        };
        let key = header("x-api-key");
        let bearer = header("authorization")
            .split_once(' ')
            .map(|(_, s)| s.trim())
            .filter(|s| !s.is_empty());
        let credentials = [key, bearer.unwrap_or("")];
        let scrub = |value: &str| {
            credentials
                .into_iter()
                .filter(|s| !s.is_empty())
                .fold(value.to_owned(), |text, t| text.replace(t, "***"))
        };
        let agent = scrub(header("user-agent"));
        let request_id = header("x-request-id");
        Some(Self {
            action,
            path: path.replace("{id}", ":id"),
            method: req.method().clone(),
            params,
            query: if is_backup_transfer(action) {
                None
            } else {
                req.uri()
                    .query()
                    .and_then(|q| super::redact::query(q, &credentials))
            },
            masked: if key.is_empty() {
                masked_jwt(req.headers())
            } else {
                masked("x-api-key", key)
            },
            body: String::new(),
            agent: agent[..agent.floor_char_boundary(agent.len().min(512))].to_owned(),
            request_id: if request_id.len() <= 64 {
                scrub(request_id)
            } else {
                String::new()
            },
            start: Instant::now(),
        })
    }
    pub(crate) async fn capture_body(&mut self, req: &mut Request) {
        if self.method != Method::GET
            && !is_backup_transfer(self.action)
            && self.action != "admin.users.auth_identities.create"
        {
            self.body = super::body::capture(req).await;
        }
    }
    pub(crate) async fn record(
        self,
        store: &Store,
        actor: &Subject,
        email: String,
        ip: Option<IpAddr>,
        res: &mut Response,
    ) -> Result<(), sqlx::Error> {
        let mut extra = Map::new();
        if let Some(run) = res
            .extensions_mut()
            .remove::<crate::affiliates::CreatedRun>()
        {
            extra.insert("run_id".into(), json!(run.0));
        }
        if let Some(query) = self.query {
            extra.insert("query".into(), json!(query));
        }
        if let Some(id) = self.params {
            extra.insert("params".into(), json!({"id":id}));
        }
        if let Some(count) = res
            .extensions_mut()
            .remove::<crate::affiliates::EligibleRelations>()
        {
            extra.insert("eligible_relations".into(), json!(count.0));
        }
        if let Some(change) = res.extensions_mut().remove::<KeyChange>() {
            extra.insert("admin_key_id".into(), json!(change.id));
            extra.insert("full_access".into(), json!(change.full_access));
            if let Some(previous) = change.previous {
                extra.insert("full_access_before".into(), json!(previous));
            }
        }
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        sqlx::query("INSERT INTO audit_logs(id,created_us,actor_user_id,actor_email,actor_role,auth_method,credential_masked,action,method,path,request_id,client_ip,user_agent,status_code,latency_ms,extra,request_body) VALUES(?,?,?,?,'admin',?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(now).bind(&actor.id).bind(email).bind(if actor.global_key.is_some(){"admin_api_key"}else{"jwt"}).bind(self.masked)
            .bind(self.action).bind(self.method.as_str()).bind(self.path).bind(self.request_id).bind(ip.map(|ip|ip.to_string()).unwrap_or_default()).bind(self.agent)
            .bind(i64::from(res.status().as_u16())).bind(i64::try_from(self.start.elapsed().as_millis()).unwrap_or(i64::MAX)).bind(Value::Object(extra).to_string())
            .bind(self.body).execute(&store.0).await?;
        Ok(())
    }
}
