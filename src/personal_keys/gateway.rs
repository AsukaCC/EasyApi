//! Personal-key HTTP authentication is separate from panel JWT authentication.
mod abuse;
mod admission;
mod auth_health;
mod billing_keys;
mod claude_client;
mod count;
mod eligibility;
mod encoded_body;
mod error_events;
pub(crate) mod fingerprint;
mod grok_composer;
mod grok_search;
mod grok_voice_billing;
mod images;
mod ingress;
mod json_body;
mod key_billing;
mod live;
mod messages;
mod model_list;
mod openai_session;
mod platform_quota;
mod profit;
mod ranked_groups;
mod realtime;
mod recovery;
mod response_model;
mod responses_ws;
mod tariff;
mod warmup;
pub(crate) use crate::settings::fast_policy::ServiceTier;
pub use responses_ws::OpenAiWsConfig;
pub(crate) use responses_ws::http::buffered_response;
pub(crate) use tariff::Tariff;
pub(crate) use tariff::group::Quote as GroupTextQuote;
pub(crate) use tariff::{CacheWrites, HaikuCache, ImageTokens, TextTokens};
mod settlement;
mod slots;
mod stream_read;
pub use settlement::recover_message_charges;
mod usage;
use crate::Store;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::net::IpAddr;

#[derive(Clone)]
struct Gateway {
    realtime: std::sync::Arc<realtime::Metrics>,
    live_origins: live::Origins,
    store: Store,
    failures: abuse::Failures,
    lookups: std::sync::Arc<auth_health::Lookups>,
    manifests: model_list::ManifestCache,
    zone: chrono_tz::Tz,
    image_limiter: images::Limiter,
    image_tasks: std::sync::Arc<images::tasks::Queue>,
    dispatch: count::Dispatch,
    ws: responses_ws::Pool,
}
impl axum::extract::FromRef<Gateway> for Store {
    fn from_ref(gateway: &Gateway) -> Self {
        gateway.store.clone()
    }
}

pub(crate) fn router(
    store: Store,
    zone: chrono_tz::Tz,
    origin: Option<&str>,
    reserve: &str,
    paid: bool,
    openai_ws: OpenAiWsConfig,
) -> anyhow::Result<Router> {
    let auth = store.8.api_key_auth_cache;
    let concurrency = usize::try_from(auth.lookup_concurrency)
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(64);
    anyhow::ensure!(
        concurrency <= tokio::sync::Semaphore::MAX_PERMITS,
        "api_key_auth_cache.lookup_concurrency exceeds service capacity"
    );
    let mut routes = Router::new();
    for path in [
        "/v1/responses",
        "/responses",
        "/backend-api/codex/responses",
    ] {
        let mut method = post(responses_ws::http::ingress);
        if openai_ws.enabled() {
            method = method.get(responses_ws::ingress);
        }
        routes = routes
            .route(path, method)
            .route(&format!("{path}/"), post(responses_ws::http::ingress))
            .route(
                &format!("{path}/{{*suffix}}"),
                post(responses_ws::http::ingress),
            );
    }
    for path in [
        "/v1/images/generations",
        "/v1/images/edits",
        "/images/generations",
        "/images/edits",
    ] {
        routes = routes.route(path, post(images::ingress));
    }
    if paid {
        routes = routes.route("/v1/messages", post(count::messages));
    }
    let gateway = std::sync::Arc::new(Gateway {
        realtime: Default::default(),
        live_origins: live::Origins::new(&store.8.mcp_origins),
        image_tasks: Default::default(),
        image_limiter: images::Limiter::new(&store.8.image_concurrency),
        ws: responses_ws::Pool::new(openai_ws, store.8.openai_ws.max_total_conns),
        store,
        failures: abuse::Failures::new(auth.invalid_abuse),
        lookups: std::sync::Arc::new(auth_health::Lookups::new(concurrency)),
        manifests: Default::default(),
        zone,
        dispatch: count::Dispatch::new(origin, reserve)?,
    });
    images::tasks::start(&gateway);
    let routes = images::tasks::routes(routes);
    Ok(routes
        .route(
            "/api/v1/admin/ops/auth-cache-invalidation/health",
            get(auth_health::read),
        )
        .route(key_billing::PATH, get(key_billing::read))
        .route(key_billing::LEGACY, get(key_billing::read))
        .route("/web_search", post(responses_ws::http::ingress))
        .route("/v1/web_search", post(responses_ws::http::ingress))
        .route("/alpha/search", post(responses_ws::http::ingress))
        .route("/v1/alpha/search", post(responses_ws::http::ingress))
        .route(
            "/backend-api/codex/alpha/search",
            post(responses_ws::http::ingress),
        )
        .route(live::CREATE, post(live::create))
        .route(live::DIRECT_CREATE, post(live::create))
        .route(live::control::CONTROL, get(live::control::handle))
        .route(live::control::DIRECT_CONTROL, get(live::control::handle))
        .route("/v1/embeddings", post(responses_ws::http::ingress))
        .route("/embeddings", post(responses_ws::http::ingress))
        .route("/v1/chat/completions", post(responses_ws::http::ingress))
        .route("/chat/completions", post(responses_ws::http::ingress))
        .route("/models", get(model_list::handle))
        .route("/v1/models", get(model_list::handle))
        .route("/backend-api/codex/models", get(model_list::handle))
        .route(
            "/api/v1/admin/dashboard/realtime",
            get(responses_ws::dashboard),
        )
        .route("/v1/messages/count_tokens", post(count::handle))
        .route("/messages/count_tokens", post(count::handle))
        .route("/v1/usage", get(read))
        .layer(axum::Extension(gateway.clone()))
        .with_state((*gateway).clone()))
}
struct Error(
    u16,
    &'static str,
    String,
    Option<Box<axum::http::HeaderValue>>,
    Option<Box<error_events::Provider>>,
    Option<Box<(String, String)>>, // verified user/key identifiers for admission diagnostics
    recovery::Advice,
);
impl Error {
    fn with_cooldown(
        mut self,
        diagnosis: &crate::accounts::availability::Diagnosis,
        g: &Gateway,
    ) -> Self {
        if self.0 == 503
            && let Some(seconds) = diagnosis.retry_seconds(g.store.8.retry_after_max_seconds)
        {
            self.3 = Some(Box::new(axum::http::HeaderValue::from(seconds)));
        }
        self
    }
    fn model_not_found(model: &str) -> Self {
        Self::new(
            404,
            "model_not_found",
            &format!("Model {model:?} is not supported by any configured account in this group"),
        )
    }
    fn new(status: u16, code: &'static str, msg: &str) -> Self {
        Self(
            status,
            code,
            msg.into(),
            None,
            None,
            None,
            Default::default(),
        )
    }
    fn http_body(&self) -> Value {
        match self.1 {
            "gateway_queue_full" | "gateway_concurrency_limit" => {
                json!({"type":"error","error":{"type":"rate_limit_error","code":self.1,"message":self.2}})
            }
            "prompt_guard_blocked"
            | "prompt_guard_unavailable"
            | "prompt_guard_invalid_response" => {
                json!({"type":"error","error":{"type":if self.0==403 {"permission_error"}else{"api_error"},"code":self.1,"message":self.2}})
            }
            "upstream_http2_stream_error"
            | "upstream_stream_read_error"
            | "upstream_stream_truncated" => {
                json!({"type":"error","error":{"type":"upstream_error","code":self.1,"message":self.2}})
            }
            "content_policy_violation"
            | "permission_error"
            | "forbidden_error"
            | "invalid_request_error"
            | "billing_error"
            | "billing_service_error"
            | "rate_limit_exceeded"
            | "rate_limit_error"
            | "overloaded_error"
            | "upstream_error"
            | "server_error"
            | "api_error"
            | "compact_not_supported"
            | "not_found_error"
            | "model_not_found" => {
                json!({"type":"error","error":{"type":self.1,"message":self.2}})
            }
            _ => json!({"code":self.1,"message":self.2}),
        }
    }
    fn responses_body(&self) -> Value {
        if let Some(body) = self.4.as_ref().and_then(|p| p.client_body.as_deref())
            && let Ok(doc) = serde_json::from_slice(body)
        {
            return doc;
        }
        if stream_read::Failure::is_code(self.1) || self.1 == "grok_missing_usage" {
            return json!({"error":{"type":"upstream_error","code":self.1,"message":self.2}});
        }
        if self.1 == "invalid_tool_declaration" {
            return json!({"error":{"type":"invalid_request_error","param":"tools","message": self.2}});
        }
        if self.1 == "model_retired" {
            return json!({"error":{"type":"invalid_request_error","code":"model_retired","message":self.2}});
        }
        let body = self.http_body();
        body.get("error")
            .map_or_else(|| body.clone(), |error| json!({"error":error}))
    }
    fn websocket_error(&self) -> Value {
        self.4.as_ref().map_or_else(
            || json!({"code": self.1, "message": self.2}),
            |p| p.public_error(),
        )
    }
    fn invalid() -> Self {
        Self::new(401, "INVALID_API_KEY", "Invalid API key")
    }
    fn storage() -> Self {
        Self::new(500, "INTERNAL_ERROR", "Failed to validate API key")
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::storage()
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::storage()
    }
}
type Result<T> = std::result::Result<T, Error>;
impl IntoResponse for Error {
    fn into_response(mut self) -> Response {
        if let Some(raw) = self.4.as_mut().and_then(|p| p.client_body.take()) {
            return (
                StatusCode::from_u16(self.0).expect("valid gateway status"),
                [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                Vec::from(raw),
            )
                .into_response();
        }
        let body = self.http_body();
        let mut response = (
            StatusCode::from_u16(self.0).expect("constant status"),
            [(header::CACHE_CONTROL, "no-store")],
            Json(body),
        )
            .into_response();
        if let Some(value) = self.3 {
            response.headers_mut().insert(header::RETRY_AFTER, *value);
        }
        response
    }
}

fn validate_credential_headers(headers: &HeaderMap) -> Result<()> {
    for (name, max) in [
        ("authorization", 256),
        ("x-api-key", 128),
        ("x-goog-api-key", 128),
    ] {
        let mut entries = headers.get_all(name).iter();
        if entries.next().is_some_and(|v| v.as_bytes().len() > max) || entries.next().is_some() {
            return Err(Error::invalid());
        }
    }
    Ok(())
}

fn credential<'a>(headers: &'a HeaderMap, query: &str) -> Result<&'a str> {
    validate_credential_headers(headers)?;
    if form_urlencoded::parse(query.as_bytes())
        .any(|(k, v)| matches!(k.as_ref(), "key" | "api_key") && !v.trim().is_empty())
    {
        return Err(Error::new(
            400,
            "api_key_in_query_deprecated",
            "API key in query parameter is deprecated. Please use Authorization header instead.",
        ));
    }
    let text = |name: &str| {
        headers
            .get(name)
            .map(|v| v.to_str().map_err(|_| Error::invalid()))
            .transpose()
    };
    let bearer = text("authorization")?
        .and_then(|s| s.split_once(' '))
        .filter(|(s, _)| s.eq_ignore_ascii_case("Bearer"))
        .map(|(_, v)| v.trim())
        .filter(|s| !s.is_empty());
    let key = bearer.or(text("x-api-key")?).filter(|s| !s.is_empty()).ok_or_else(|| {
        Error::new(401, "API_KEY_REQUIRED", "API key is required in Authorization header (Bearer scheme), x-api-key header, or x-goog-api-key header")
    })?;
    if key.len() > 128 {
        return Err(Error::invalid());
    }
    Ok(key)
}
fn allowed(peer: Option<IpAddr>, policy: &super::dto::Policy) -> Result<bool> {
    let white = policy.ip_whitelist.as_deref().unwrap_or_default();
    let black = policy.ip_blacklist.as_deref().unwrap_or_default();
    if white.is_empty() && black.is_empty() {
        return Ok(true);
    }
    let Some(peer) = peer else { return Ok(false) };
    let matches = |rules: &[String]| -> Result<bool> {
        let mut found = false;
        for rule in rules {
            if let Ok(ip) = rule.parse::<IpAddr>() {
                found |= ip.to_canonical() == peer.to_canonical();
            } else {
                let net = rule.parse::<ipnet::IpNet>().map_err(|_| Error::storage())?;
                // Go's IPNet normalizes the masked network and the peer separately.
                // A native IPv6 network (including ::/0) never contains IPv4 peers.
                found |= match (net, peer.to_canonical()) {
                    (ipnet::IpNet::V6(n), IpAddr::V4(ip)) => {
                        n.network().to_ipv4_mapped().is_some() && n.contains(&ip.to_ipv6_mapped())
                    }
                    (_, ip) => net.contains(&ip),
                };
            }
        }
        Ok(found)
    };
    Ok(!matches(black)? && (white.is_empty() || matches(white)?))
}
async fn read(State(g): State<Gateway>, req: Request) -> Result<Response> {
    let (req, _) = req.into_parts();
    let (_, _, auth) = g.authenticate(&req, false, None).await?;
    let result = usage::lookup(&g, auth, req.uri.query().unwrap_or("")).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(result)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cidrs_keep_address_families_and_go_mapped_prefix_semantics() {
        for (rule, address, expected) in [
            ("::/0", "192.0.2.17", false),
            ("::/0", "2001:db8::17", true),
            ("::ffff:192.0.2.20/120", "192.0.2.17", true),
            ("::ffff:192.0.2.20/95", "192.0.2.17", false),
            ("192.0.2.0/24", "::ffff:192.0.2.17", true),
            ("2001:db8:1::/48", "2001:db8:2::1", false),
        ] {
            let policy = super::super::dto::Policy {
                ip_whitelist: Some(vec![rule.into()]),
                ..Default::default()
            };
            assert_eq!(
                allowed(Some(address.parse().unwrap()), &policy).ok(),
                Some(expected),
                "{rule} {address}"
            );
        }
    }
}
