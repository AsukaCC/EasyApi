use super::ok;
use crate::{
    Store,
    auth::{Admin, Error},
};
use axum::{
    Json,
    extract::{ConnectInfo, MatchedPath, Request, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

const WINDOW: Duration = Duration::from_secs(60);
const MAX_RPM: i64 = 100_000;

#[derive(Clone, Copy, Serialize, Default)]
pub(super) struct Settings {
    enabled: bool,
    user_rpm: i64,
    heavy_rpm: i64,
    exempt_admin: bool,
    public_ip_rpm: i64,
}

impl Settings {
    fn initial() -> Self {
        Self {
            enabled: true,
            user_rpm: 240,
            heavy_rpm: 60,
            exempt_admin: true,
            public_ip_rpm: 300,
        }
    }
}

impl<'de> Deserialize<'de> for Settings {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = Settings;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("panel rate limit settings object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Settings, A::Error> {
                let mut s = Settings::default();
                // encoding/json matches field names without case sensitivity and ignores null scalar assignments.
                while let Some(name) = map.next_key::<String>()? {
                    match name.to_ascii_lowercase().as_str() {
                        "enabled" => {
                            s.enabled = map.next_value::<Option<bool>>()?.unwrap_or(s.enabled)
                        }
                        "exempt_admin" => {
                            s.exempt_admin =
                                map.next_value::<Option<bool>>()?.unwrap_or(s.exempt_admin)
                        }
                        "user_rpm" => {
                            s.user_rpm = map.next_value::<Option<i64>>()?.unwrap_or(s.user_rpm)
                        }
                        "heavy_rpm" => {
                            s.heavy_rpm = map.next_value::<Option<i64>>()?.unwrap_or(s.heavy_rpm)
                        }
                        "public_ip_rpm" => {
                            s.public_ip_rpm =
                                map.next_value::<Option<i64>>()?.unwrap_or(s.public_ip_rpm)
                        }
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(s)
            }
        }
        d.deserialize_map(Fields)
    }
}

#[derive(Default)]
struct Windows {
    entries: HashMap<Bucket, (Instant, i64)>,
    sweep: Option<Instant>,
}

#[derive(Hash, PartialEq, Eq)]
enum Bucket {
    PaymentVerify(IpAddr),
    Public(IpAddr),
    User(String),
    Mcp(String),
    Heavy(String),
}

impl Windows {
    fn charge(&mut self, key: Bucket, limit: i64, now: Instant) -> Option<u64> {
        if limit == 0 {
            return None;
        }
        if self.sweep.is_none_or(|at| at <= now) {
            self.entries.retain(|_, (end, _)| *end > now);
            self.sweep = Some(now + WINDOW);
        }
        let entry = self.entries.entry(key).or_insert((now + WINDOW, 0));
        if entry.0 <= now {
            *entry = (now + WINDOW, 0);
        }
        entry.1 = entry.1.saturating_add(1);
        (entry.1 > limit).then(|| (entry.0 - now).as_nanos().div_ceil(1_000_000_000) as u64)
    }
}

#[derive(Default)]
pub(crate) struct Runtime {
    cached: tokio::sync::Mutex<Option<(Instant, Settings)>>,
    windows: Mutex<Windows>,
}

impl Store {
    async fn rate_settings(&self) -> Result<Settings, Error> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT panel_rate_limit_settings FROM panel_settings WHERE singleton=1",
        )
        .fetch_one(&self.0)
        .await?;
        let mut s: Settings = raw
            .as_deref()
            .and_then(|s| {
                serde_json::from_str::<Option<Settings>>(s)
                    .ok()
                    .map(Option::unwrap_or_default)
            })
            .unwrap_or_else(Settings::initial);
        s.user_rpm = s.user_rpm.clamp(0, MAX_RPM);
        s.heavy_rpm = s.heavy_rpm.clamp(0, MAX_RPM);
        s.public_ip_rpm = s.public_ip_rpm.clamp(0, MAX_RPM);
        Ok(s)
    }

    async fn cached_limits(&self) -> Settings {
        let mut cache = self.3.cached.lock().await;
        let now = Instant::now();
        let (expires, mut s) = cache.unwrap_or((now, Settings::initial()));
        if now >= expires {
            let ttl = match self.rate_settings().await {
                Ok(fresh) => {
                    s = fresh;
                    WINDOW
                }
                Err(_) => Duration::from_secs(5),
            };
            *cache = Some((now + ttl, s));
        }
        s
    }

    async fn save_rate_settings(
        &self,
        claims: &crate::auth::AdminProof,
        settings: Settings,
    ) -> Result<Response, Error> {
        let mut cache = self.3.cached.lock().await;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let admin = Self::admin_on(&mut tx, claims).await?;
        if !crate::admin_compliance::accepted_on(&mut tx, &admin.id).await? {
            return Ok(crate::admin_compliance::locked());
        }
        sqlx::query("UPDATE panel_settings SET panel_rate_limit_settings=? WHERE singleton=1")
            .bind(json!(settings).to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        *cache = Some((Instant::now() + WINDOW, settings));
        Ok(ok(settings).into_response())
    }
}

pub(super) async fn read(State(store): State<Store>, _: Admin) -> Result<Json<Value>, Error> {
    Ok(ok(store.rate_settings().await?))
}

pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Option<Settings>>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let s = match body {
        Ok(Json(s)) => s.unwrap_or_default(),
        Err(_) => return Ok(bad("Invalid request: invalid panel rate limit settings")),
    };
    let rates = [s.public_ip_rpm, s.user_rpm, s.heavy_rpm];
    if rates.iter().any(|n| *n < 0) {
        return Ok(bad("rate limit values cannot be negative"));
    }
    if rates.iter().any(|n| *n > MAX_RPM) {
        return Ok(bad("rate limit values must be at most 100000"));
    }
    store.save_rate_settings(&claims, s).await
}

fn bad(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"code":400,"message":message})),
    )
        .into_response()
}

fn public(ip: IpAddr) -> bool {
    if ip.is_unspecified() || ip.is_multicast() || ip.is_loopback() {
        return false;
    }
    match ip {
        IpAddr::V4(ip) => !ip.is_private() && !ip.is_link_local() && ip != Ipv4Addr::BROADCAST,
        IpAddr::V6(ip) => !ip.is_unique_local() && !ip.is_unicast_link_local(),
    }
}

pub(crate) async fn public_ip(State(store): State<Store>, req: Request, next: Next) -> Response {
    if let Some(ip) = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|p| p.0.ip().to_canonical())
        .filter(|ip| public(*ip))
    {
        let settings = store.cached_limits().await;
        if settings.enabled
            && settings.public_ip_rpm > 0
            && let Some(retry) = store.3.windows.lock().ok().and_then(|mut w| {
                w.charge(Bucket::Public(ip), settings.public_ip_rpm, Instant::now())
            })
        {
            return limited(retry);
        }
    }
    next.run(req).await
}

fn limited(retry: u64) -> Response {
    (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER,retry.to_string())],
        Json(json!({"code":"RATE_LIMITED","message":"Too many requests, please slow down and try again later"}))).into_response()
}

pub(crate) async fn payment_verify(
    State(store): State<Store>,
    req: Request,
    next: Next,
) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|p| p.0.ip());
    let proxies = req.extensions().get::<crate::TrustedProxies>();
    let resolved = match store.0.acquire().await {
        Ok(mut db) => super::reported_ip(&mut db, req.headers(), peer, proxies)
            .await
            .ok()
            .flatten(),
        Err(_) => None,
    };
    let ip = resolved.or(peer).unwrap_or(Ipv4Addr::UNSPECIFIED.into());
    let retry = store
        .3
        .windows
        .lock()
        .ok()
        .and_then(|mut w| w.charge(Bucket::PaymentVerify(ip), 20, Instant::now()));
    if let Some(seconds) = retry {
        return (StatusCode::TOO_MANY_REQUESTS,[(header::RETRY_AFTER,seconds.to_string())],
            Json(json!({"error":"rate limit exceeded","message":"Too many requests, please try again later"}))).into_response();
    }
    next.run(req).await
}

enum Scope {
    Admin,
    Member,
    Payment,
    Heavy,
}

pub(crate) fn uses_member_jwt(path: &str) -> bool {
    matches!(
        scope(path),
        Some(Scope::Member | Scope::Payment | Scope::Heavy)
    )
}

fn scope(path: &str) -> Option<Scope> {
    let panel = path.strip_prefix("/api/v1/")?;
    let (group, rest) = panel.split_once('/').unwrap_or((panel, ""));
    match group {
        // Admin routes charged in the common guard already have a verified identity.
        // These two acknowledgement endpoints run outside that guard.
        "admin" if matches!(rest, "compliance" | "compliance/accept") => Some(Scope::Admin),
        "channel-monitor-v2" if rest == "public/matrix" => None,
        "usage" | "channel-monitor-v2" => Some(Scope::Heavy),
        "user" if rest.starts_with("api-keys/") && rest.ends_with("/usage/daily") => {
            Some(Scope::Heavy)
        }
        "payment" if !rest.starts_with("public/") && !rest.starts_with("webhook/") => {
            Some(Scope::Payment)
        }
        "auth" if matches!(rest, "me" | "revoke-all-sessions" | "oauth/bind-token") => {
            Some(Scope::Member)
        }
        "announcements" if rest == "public" => None,
        "user" | "usage-guide" | "keys" | "groups" | "channels" | "announcements" | "tickets"
        | "redeem" | "subscriptions" => Some(Scope::Member),
        _ => None,
    }
}

pub(crate) async fn authenticated(
    State(store): State<Store>,
    path: MatchedPath,
    req: Request,
    next: Next,
) -> Result<Response, crate::user_directory::Error> {
    if let Some(scope) = scope(path.as_str()) {
        let settings = store.cached_limits().await;
        let heavy = matches!(scope, Scope::Heavy);
        if settings.enabled && (settings.user_rpm > 0 || (heavy && settings.heavy_rpm > 0)) {
            let (id, role) = {
                let mut db = store.0.acquire().await?;
                match scope {
                    Scope::Admin => {
                        let claims = store.admin_claims(req.headers())?;
                        let who = Store::admin_on(&mut db, &claims).await?;
                        (who.id, who.role)
                    }
                    Scope::Payment => {
                        crate::user_directory::payment_owner_role(&store, &mut db, req.headers())
                            .await?
                    }
                    _ => store.panel_owner_role_on(&mut db, req.headers()).await?,
                }
            };
            if let Some(response) = charge(&store, settings, id, &role, heavy) {
                return Ok(response);
            }
        }
    }
    Ok(next.run(req).await)
}

pub(crate) async fn mcp(store: &Store, owner: &str, role: &str) -> Option<Response> {
    let settings = store.cached_limits().await;
    if !settings.enabled || settings.exempt_admin && role == "admin" {
        return None;
    }
    store
        .3
        .windows
        .lock()
        .ok()?
        .charge(Bucket::Mcp(owner.into()), settings.user_rpm, Instant::now())
        .map(limited)
}

pub(crate) async fn admin(store: &Store, owner: &str) -> Option<Response> {
    let settings = store.cached_limits().await;
    charge(store, settings, owner.to_owned(), "admin", false)
}

fn charge(
    store: &Store,
    settings: Settings,
    id: String,
    role: &str,
    heavy: bool,
) -> Option<Response> {
    if !settings.enabled || (settings.exempt_admin && role == "admin") {
        return None;
    }
    let mut windows = store.3.windows.lock().ok()?;
    let now = Instant::now();
    windows
        .charge(Bucket::User(id.clone()), settings.user_rpm, now)
        .or_else(|| {
            if heavy {
                windows.charge(Bucket::Heavy(id), settings.heavy_rpm, now)
            } else {
                None
            }
        })
        .map(limited)
}
