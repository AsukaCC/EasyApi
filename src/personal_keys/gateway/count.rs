//! Messages compatibility ingress. Generation and token counting both use
//! the OpenAI account pool. Never fall back to a legacy provider.
pub(super) mod response;
pub(super) mod routing;
use super::{Error, Gateway, Result, usage};
use crate::accounts::dispatch;
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use reqwest::{Client, Url};
use serde_json::{Map, Value};
use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Semaphore;

pub(super) const REQUEST_LIMIT: usize = 8 * 1024 * 1024;
pub(super) use crate::gemini_config::Transport;
struct AccountClient {
    account: String,
    proxy_tag: Option<Vec<u8>>,
    protocol: crate::gemini_config::Protocol,
    resolved_host: Option<String>,
    addresses: Vec<SocketAddr>,
    client: Client,
}

#[derive(Clone)]
pub(super) struct Dispatch {
    pub(super) client: Client,
    account_clients: Arc<Mutex<VecDeque<AccountClient>>>,
    pub(super) reserve: i128,
    pub(super) slots: Arc<Semaphore>,
}
impl Dispatch {
    pub(super) fn new(reserve: &str) -> anyhow::Result<Self> {
        let reserve = crate::groups::point_units(reserve, 8)
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| anyhow::anyhow!("invalid minimum balance reserve"))?;
        Ok(Self {
            client: Self::client_builder().build()?,
            account_clients: Default::default(),
            reserve,
            slots: Arc::new(Semaphore::new(32)),
        })
    }
    fn client_builder() -> reqwest::ClientBuilder {
        Client::builder()
            .http1_only()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(5))
    }
    pub(super) fn account_client(
        &self,
        account_id: &str,
        proxy: Option<&crate::proxies::ForwardProxy>,
        url: &Url,
        addresses: Vec<SocketAddr>,
        openai: Option<&crate::gemini_config::OpenAiHttp2>,
    ) -> Result<Transport> {
        use crate::gemini_config::Protocol;
        let key = proxy.and_then(|p| p.http_proxy_key);
        let protocol = openai.map_or(Protocol::Http1, |p| p.protocol(true, key.as_ref()));
        let feedback = key.filter(|_| protocol == Protocol::OpenAiHttp2);
        if proxy.is_none() && addresses.is_empty() && protocol == Protocol::Http1 {
            return Ok(Transport::new(self.client.clone(), feedback));
        }
        let host = if addresses.is_empty() {
            None
        } else {
            Some(
                url.host_str()
                    .ok_or_else(Error::storage)?
                    .trim_matches(['[', ']']),
            )
        };
        let mut cache = self.account_clients.lock().map_err(|_| Error::storage())?;
        if let Some(index) = cache.iter().position(|c| {
            c.protocol == protocol
                && c.account == account_id
                && c.proxy_tag.as_ref() == proxy.map(|p| &p.tag)
                && c.resolved_host.as_deref() == host
                && c.addresses == addresses
        }) {
            let entry = cache.remove(index).expect("index from current cache");
            let client = entry.client.clone();
            cache.push_front(entry);
            return Ok(Transport::new(client, feedback));
        }
        let mut builder = Self::client_builder();
        if let Some(proxy) = proxy {
            builder = builder.proxy(proxy.route.clone());
        }
        if let Some(host) = host {
            builder = builder.resolve_to_addrs(host, &addresses);
        }
        let transport = protocol.build(builder, key).map_err(|_| Error::storage())?;
        let client = transport.client.clone();
        cache.retain(|entry| entry.account != account_id);
        cache.truncate(31);
        cache.push_front(AccountClient {
            protocol,
            account: account_id.to_owned(),
            proxy_tag: proxy.map(|p| p.tag.clone()),
            resolved_host: host.map(str::to_owned),
            addresses,
            client: client.clone(),
        });
        Ok(transport)
    }
}
fn capacity() -> Error {
    Error::new(503, "api_error", "Service temporarily unavailable")
}
fn invalid(message: &str) -> Error {
    Error::new(400, "invalid_request_error", message)
}

pub(super) async fn messages(State(mut g): State<Gateway>, req: Request) -> Response {
    use super::slots::stream::{Wire, respond};
    g.store.pin_gateway_policy();
    respond(Wire::Messages, g.store.8.concurrency_ping(), async move {
        process(g, req, true).await.into_response()
    })
    .await
}
pub(super) async fn handle(State(mut g): State<Gateway>, req: Request) -> Result<Response> {
    g.store.pin_gateway_policy();
    process(g, req, false).await
}
async fn process(g: Gateway, req: Request, paid: bool) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let mut attempt = None;
    let endpoint = if paid {
        super::error_events::Endpoint::Messages
    } else {
        super::error_events::Endpoint::CountTokens
    };
    let billing = !g.store.8.simple_mode;
    let (key, peer, auth) = match g
        .authenticate(&parts, billing, Some((&mut attempt, endpoint)))
        .await
    {
        Ok(auth) => auth,
        Err(e) => {
            if let Some(a) = &attempt {
                a.failed(&g.store, &e).await;
            }
            return Err(e);
        }
    };
    let first = async {
        let permission =
            if !super::model_list::multiple_bindings(auth.row.ordered_groups.as_deref())?
                && auth.row.group_platform.as_deref() == Some("openai")
            {
                if let Some(a) = &mut attempt {
                    a.http_platform = Some("openai".into());
                }
                let config = serde_json::from_str(
                    auth.row
                        .group_config
                        .as_deref()
                        .ok_or_else(Error::storage)?,
                )?;
                super::responses_ws::http::provider_messages::permission("openai", &config)
            } else {
                Ok(())
            };
        let route = if paid {
            None
        } else {
            routing::Route::for_key(&auth.row, "count_tokens")?
        };
        let cap = auth.row.owner_concurrency;
        let client = RequestKey {
            key: key.to_owned(),
            billing,
            peer,
            principal: (&auth.row).into(),
        };
        auth.finish(&g).await?;
        permission?;
        Ok::<_, Error>((client, cap, route))
    }
    .await;
    let (client, cap, route) = match first {
        Ok(k) => k,
        Err(e) => {
            if let Some(a) = &attempt {
                a.failed(&g.store, &e).await;
            }
            return Err(e);
        }
    };
    let store = g.store.clone();
    let result = async {
        let slot = g
            .openai
            .dispatch
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| capacity())?;
        let body_limit = if paid {
            REQUEST_LIMIT
        } else {
            g.store.8.max_body_size.unwrap_or(256 << 20)
        };
        let bytes = tokio::time::timeout(Duration::from_secs(30), to_bytes(body, body_limit))
            .await
            .map_err(|_| Error::new(408, "invalid_request_error", "Request timed out"))?
            .map_err(|err| {
                if std::error::Error::source(&err)
                    .is_some_and(|e| e.is::<http_body_util::LengthLimitError>())
                {
                    Error::new(413, "invalid_request_error", "Request body too large")
                } else {
                    invalid("Failed to read request body")
                }
            })?;
        let bytes = super::json_body::normalize(bytes, body_limit)?;
        if bytes.is_empty() {
            return Err(invalid("Request body is empty"));
        }
        let payload: Map<String, Value> =
            serde_json::from_slice(&bytes).map_err(|_| invalid("Failed to parse request body"))?;
        if !paid
            && (payload.get("model").is_some_and(|v| !v.is_string())
                || payload.get("stream").is_some_and(|v| !v.is_boolean()))
        {
            return Err(invalid("Failed to parse request body"));
        }
        let model = payload
            .get("model")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("model is required"))?;
        let streaming = payload.get("stream").and_then(Value::as_bool) == Some(true);
        if let Some(a) = &mut attempt {
            a.identify(model, streaming);
        }
        if paid && streaming {
            super::slots::stream::streaming(model)
        }
        use super::responses_ws::http::provider_messages;
        if !paid {
            let route = route.ok_or_else(capacity)?;
            let target = {
                let mut db = g.store.0.acquire().await?;
                route
                    .resolve(&g, &mut db, model, "count_tokens", attempt.as_mut())
                    .await?
                    .filter(|t| t.platform == super::openai::NAME)
                    .ok_or_else(capacity)?
            };
            if let Some(a) = &mut attempt {
                a.http_platform = Some(target.platform.into());
                a.identify(&target.model, false);
            }
            if dispatch::retired(&target.model) {
                return Err(invalid(
                    "GPT-5.4 and GPT-5.5 model families have been retired",
                ));
            }
            return super::responses_ws::input_tokens::Request {
                headers: parts.headers,
                bytes,
                payload,
                target,
            }
            .forward(&g, &client, slot)
            .await;
        }
        let mut auth = client.authorize(&g, false).await?;
        let mut principal = super::ingress::ModerationPrincipal::from(&auth.row);
        if !provider_messages::routes(
            &g,
            &mut auth,
            model,
            attempt.as_mut(),
            &mut principal.provider,
        )
        .await?
        {
            return Err(capacity());
        }
        if payload.get("stream").is_some_and(|s| !s.is_boolean()) {
            return Err(invalid("invalid stream field type"));
        }
        auth.finish(&g).await?;
        principal
            .check(
                &g,
                "/v1/messages",
                model,
                crate::settings::risk_control::Body::Messages(&payload),
            )
            .await?;
        let user_slot =
            super::slots::user(&g, &client.principal.owner, &client.principal.key, cap).await?;
        let call = provider_messages::Request {
            schemas: super::responses_ws::tool_schema::Repairs::read(&bytes, &payload),
            principal: client.principal,
            openai_session: super::openai_session::Session::from_messages(
                &g,
                &parts.headers,
                &bytes,
                model,
            ),
            identity: provider_messages::Identity::read(&bytes, &payload, &parts.headers),
            platform: principal.provider,
            key: client.key,
            peer,
            headers: parts.headers,
            estimate: bytes.len() as u64,
            payload,
        };
        drop(bytes);
        call.launch(g, slot, user_slot, &mut attempt).await
    }
    .await;
    if let (Some(a), Err(e)) = (&attempt, &result) {
        a.failed(&store, e).await;
    }
    result
}

pub(super) fn strip_empty_text_blocks(payload: &mut Map<String, Value>) {
    fn clean_content(parent: &mut Value) {
        if let Some(blocks) = parent.get_mut("content").and_then(Value::as_array_mut) {
            blocks.retain_mut(|block| {
                if block["type"] == "tool_result" {
                    clean_content(block);
                }
                !(block["type"] == "text" && block["text"] == "")
            });
        }
    }
    if let Some(messages) = payload.get_mut("messages").and_then(Value::as_array_mut) {
        messages.iter_mut().for_each(clean_content);
    }
}

pub(in crate::personal_keys::gateway) struct RequestKey {
    pub(in crate::personal_keys::gateway) key: String,
    billing: bool,
    peer: Option<IpAddr>,
    principal: super::ingress::ModerationPrincipal,
}

impl RequestKey {
    pub(in crate::personal_keys::gateway) async fn authorize(
        &self,
        g: &Gateway,
        writable: bool,
    ) -> Result<usage::Authorized> {
        let auth = usage::authorize(g, &self.key, self.peer, self.billing, writable).await?;
        if !self.principal.matches_binding(&auth.row) {
            return Err(Error::new(
                409,
                "request_conflict",
                "API key routing changed during admission",
            ));
        }
        Ok(auth)
    }
}

pub(super) fn sanitize_beta_fields(outbound: &HeaderMap, payload: &mut Map<String, Value>) {
    let beta = outbound
        .get("anthropic-beta")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let has = |token| beta.split(',').any(|part| part.trim() == token);
    if !has("context-management-2025-06-27") {
        payload.remove("context_management");
    }
    if !has("server-side-fallback-2026-07-01") {
        payload.remove("fallbacks");
        if !has("fallback-credit-2026-07-01") && !has("fallback-credit-2026-06-01") {
            payload.remove("fallback_credit_token");
        }
    }
}
