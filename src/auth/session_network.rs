use super::{Claims, Error};
use crate::Store;
use axum::{
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{HeaderMap, header},
    middleware::Next,
    response::Response,
};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;

struct Network {
    hash: Option<String>,
    ip: String,
    agent: String,
    method: String,
    path: String,
}

tokio::task_local! { static NETWORK: Network; }

pub(super) fn current_hash() -> Option<String> {
    NETWORK.try_with(|n| n.hash.clone()).ok().flatten()
}

fn user_agent(headers: &HeaderMap) -> String {
    let Some(raw) = headers.get(header::USER_AGENT) else {
        return String::new();
    };
    let text: String = raw
        .as_bytes()
        .utf8_chunks()
        .map(|part| part.valid())
        .collect();
    let text = text.trim();
    text[..text.floor_char_boundary(text.len().min(512))].to_owned()
}

pub(crate) fn routes(router: axum::Router, store: Store) -> axum::Router {
    router.route_layer(axum::middleware::from_fn_with_state(store, context))
}

async fn context(
    State(store): State<Store>,
    path: MatchedPath,
    req: Request,
    next: Next,
) -> Result<Response, Error> {
    let path = path.as_str();
    let admin = path.starts_with("/api/v1/admin/") || path == "/api/v1/pages";
    let member = crate::settings::rate::uses_member_jwt(path) || path == "/api/v1/pages/{slug}";
    let plaza = path == "/api/v1/model-plaza";
    if !(admin || member || plaza || path.starts_with("/api/v1/auth/"))
        || super::mcp::transport::private_principal().is_some()
    {
        return Ok(next.run(req).await);
    }
    let ip = if let Some(peer) = req
        .extensions()
        .get::<crate::settings::ops::system_logs::access::Peer>()
    {
        peer.0
    } else {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|p| p.0.ip());
        crate::settings::reported_ip(
            &mut *store.0.acquire().await?,
            req.headers(),
            peer,
            req.extensions().get::<crate::TrustedProxies>(),
        )
        .await?
    };
    let ip = ip.map(|ip| ip.to_string()).unwrap_or_default();
    let agent = user_agent(req.headers());
    let hash = if ip.is_empty() && agent.is_empty() {
        None
    } else {
        let digest = Sha256::digest(format!("{ip}\n{}", agent.trim()).as_bytes());
        Some(hex::encode(&digest[..16]))
    };
    let network = Network {
        hash,
        ip,
        agent,
        method: req.method().to_string(),
        path: path.to_owned(),
    };
    NETWORK
        .scope(network, async {
            let browser = if path == crate::settings::ops::ws::PATH {
                crate::settings::ops::ws::browser_jwt(req.headers())
            } else {
                None
            };
            let admin_key = admin
                && req
                    .headers()
                    .get("x-api-key")
                    .is_some_and(|key| !key.is_empty());
            let token = if browser.is_some() || admin_key || !(member || admin) {
                browser
            } else {
                Store::bearer(req.headers()).ok()
            };
            if let Some(token) = token {
                store.check_panel_session(token, member).await?;
            }
            Ok(next.run(req).await)
        })
        .await
}

impl Store {
    pub const SESSION_BINDING_SETTING: &'static str = "session_binding_enabled";

    pub(crate) async fn network_binding_enabled(
        db: &mut sqlx::SqliteConnection,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM session_security_settings WHERE name=? AND value='true')",
        )
        .bind(Self::SESSION_BINDING_SETTING)
        .fetch_one(db)
        .await
    }

    pub(crate) async fn check_panel_session(
        &self,
        raw: &str,
        record_activity: bool,
    ) -> Result<(), Error> {
        let Ok(claims) = self.decode_claims(raw) else {
            // Let the endpoint report its normal token or cookie validation error.
            return Ok(());
        };
        self.check_network_claims(&claims).await?;
        if record_activity {
            self.touch_panel_activity(&claims).await;
        }
        Ok(())
    }

    async fn check_network_claims(&self, claims: &Claims) -> Result<(), Error> {
        let Some(expected) = claims.bnd.as_deref().filter(|v| !v.is_empty()) else {
            return Ok(());
        };
        if current_hash()
            .as_deref()
            .is_none_or(|actual| actual == expected)
        {
            return Ok(());
        }
        if !Self::network_binding_enabled(&mut *self.0.acquire().await?).await? {
            return Ok(());
        }
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if !Self::network_binding_enabled(&mut tx).await? {
            return Ok(());
        }
        let user = Self::access_on(&mut tx, claims).await?;
        sqlx::query("DELETE FROM auth_sessions WHERE sid=? AND user_id=?")
            .bind(&claims.sid)
            .bind(&user.id)
            .execute(&mut *tx)
            .await?;
        let (method, path, ip, agent) = NETWORK.with(|n| {
            (
                n.method.clone(),
                n.path.clone(),
                n.ip.clone(),
                crate::monitor_sample(&n.agent),
            )
        });
        let audit = sqlx::query("INSERT INTO audit_logs(id,created_us,actor_user_id,actor_email,actor_role,auth_method,action,method,path,client_ip,user_agent,status_code)
            VALUES(?,CAST(unixepoch('subsec')*1000000 AS INTEGER),?,?,?,'jwt','auth.session_binding.mismatch',?,?,?,?,401)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(user.id).bind(user.email).bind(user.role)
            .bind(method).bind(path).bind(ip).bind(agent).execute(&mut *tx).await;
        tx.commit().await?;
        if audit.is_err() {
            eprintln!("Failed to record session binding mismatch audit");
        }
        Err(Error::SessionBindingMismatch)
    }
}
