mod antigravity;
pub(super) mod bedrock_cc;
mod bedrock_profile;
mod fallback;
mod native;
mod queue;
pub(super) mod rectify;
pub(super) mod response;
pub(super) mod routing;
mod session;
mod switch;
use super::{Error, Gateway, Result, eligibility, profit::MessagesPricing, usage};
use crate::accounts::dispatch::{self, Route, Unavailable};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, header},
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
pub(super) use switch::Original;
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
    origin: Option<String>,
    account_clients: Arc<Mutex<VecDeque<AccountClient>>>,
    profiles: Arc<bedrock_profile::Profiles>,
    pub(super) reserve: i128,
    pub(super) slots: Arc<Semaphore>,
}
impl Dispatch {
    pub(super) fn new(origin: Option<&str>, reserve: &str) -> anyhow::Result<Self> {
        let origin = origin
            .map(|s| -> anyhow::Result<String> {
                let url = Url::parse(s).map_err(|_| anyhow::anyhow!("invalid Anthropic origin"))?;
                let raw = url.origin().ascii_serialization();
                let local = url
                    .host_str()
                    .and_then(|h| h.trim_matches(['[', ']']).parse::<IpAddr>().ok())
                    .is_some_and(|ip| ip.is_loopback());
                anyhow::ensure!(
                    s.trim_end_matches('/') == raw
                        && (url.scheme() == "https" || url.scheme() == "http" && local),
                    "expected an exact HTTPS origin or literal loopback HTTP origin"
                );
                Ok(raw)
            })
            .transpose()?;
        let reserve = crate::groups::point_units(reserve, 8)
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| anyhow::anyhow!("invalid minimum balance reserve"))?;
        Ok(Self {
            client: Self::client_builder().build()?,
            origin,
            account_clients: Default::default(),
            profiles: Default::default(),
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
    pub(super) async fn anthropic_client(&self, route: &Route) -> Result<Client> {
        let addresses = route
            .destination
            .addresses()
            .await
            .map_err(|_| capacity())?;
        self.account_client(
            &route.account_id,
            route.proxy.as_ref().filter(|_| {
                !route
                    .direct_oauth
                    .as_ref()
                    .is_some_and(|oauth| oauth.custom_relay)
            }),
            &route.destination.url,
            addresses,
            None,
        )
        .map(|transport| transport.client)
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

pub(super) async fn messages(State(g): State<Gateway>, req: Request) -> Response {
    use super::slots::stream::{Wire, respond};
    respond(Wire::Messages, g.store.8.concurrency_ping(), async move {
        process(g, req, true).await.into_response()
    })
    .await
}
pub(super) async fn handle(State(g): State<Gateway>, req: Request) -> Result<Response> {
    process(g, req, false).await
}
pub(super) async fn process(g: Gateway, req: Request, paid: bool) -> Result<Response> {
    let mut pricing = MessagesPricing::now(g.zone);
    let (parts, body) = req.into_parts();
    let forced = parts.uri.path().starts_with("/antigravity/v1/");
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
        let permission = if !forced
            && (!paid || parts.uri.path() == "/v1/messages")
            && !super::model_list::multiple_bindings(auth.row.ordered_groups.as_deref())?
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
        let route = if forced {
            None
        } else {
            routing::Route::for_key(&auth.row, if paid { "messages" } else { "count_tokens" })?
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
        let slot = g.openai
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
        pricing.requested_model = model.to_owned();
        let streaming = payload.get("stream").and_then(Value::as_bool) == Some(true);
        if let Some(a) = &mut attempt {
            a.identify(model, streaming);
        }
        if paid && streaming {
            super::slots::stream::streaming(model)
        }
        if forced && !paid {
            if let Some(a) = &mut attempt {
                a.http_platform = Some("antigravity".into());
                a.identify(model, streaming);
            }
            return antigravity::count(&g, &client, model, None, &mut pricing).await;
        }
        let target = if let Some(route) = route {
            let mut db = g.store.0.acquire().await?;
            let target = route
                .resolve(
                    &g,
                    &mut db,
                    model,
                    if paid { "messages" } else { "count_tokens" },
                    attempt.as_mut(),
                )
                .await?;
            target.filter(|t| !paid || t.platform == "antigravity")
        } else {
            None
        };
        let (count_target, messages_target) = if paid { (None, target) } else { (target, None) };
        if let Some(target) = count_target {
            if let Some(a) = &mut attempt {
                a.http_platform = Some(target.platform.into());
                a.identify(&target.model, target.platform == "antigravity" && streaming);
            }
            if dispatch::retired(&target.model) {
                return Err(invalid(
                    "GPT-5.4 and GPT-5.5 model families have been retired",
                ));
            }
            if target.platform == "antigravity" {
                return antigravity::count(&g, &client, model, Some(&target), &mut pricing).await;
            }
            if target.platform != "grok" {
                return super::responses_ws::input_tokens::Request {
                    headers: parts.headers,
                    bytes,
                    payload,
                    target,
                }
                .forward(&g, &client, slot)
                .await;
            }
            let routed_model = target.model;
            let count = tokio::task::spawn_blocking(move || {
                let _slot = slot;
                super::responses_ws::http::provider_messages::local_count(
                    &bytes,
                    payload,
                    &routed_model,
                )
            })
            .await
            .map_err(|_| Error::storage())??;
            return Ok(axum::Json(serde_json::json!({"input_tokens":count})).into_response());
        }
        let cli_version = if paid {
            super::claude_client::version(&parts.headers, &payload)
        } else {
            super::claude_client::agent_version(&parts.headers)
        };
        let user_slot = if paid {
            use super::responses_ws::http::provider_messages;
            let mut auth = client.authorize(&g, false).await?;
            let mut principal = super::ingress::ModerationPrincipal::from(&auth.row);
            let antigravity = forced || messages_target.is_some();
            if antigravity {
                principal.provider = "antigravity".into();
                if let Some(a) = &mut attempt {
                    a.http_platform = Some("antigravity".into());
                }
            }
            let bridge = !antigravity
                && parts.uri.path() == "/v1/messages"
                && provider_messages::routes(
                    &g,
                    &mut auth,
                    model,
                    attempt.as_mut(),
                    &mut principal.provider,
                )
                .await?;
            if bridge && payload.get("stream").is_some_and(|s| !s.is_boolean()) {
                return Err(invalid("invalid stream field type"));
            }
            if !bridge
                && let Some(version) = cli_version
                && let Some(message) = crate::settings::claude_versions::read(&mut auth.tx)
                    .await?
                    .rejection(version)
            {
                return Err(invalid(&message));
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
            if bridge {
                let call = provider_messages::Request {
                    schemas: super::responses_ws::tool_schema::Repairs::read(&bytes, &payload),
                    principal: client.principal,
                    openai_session: if principal.provider == "openai" {
                        super::openai_session::Session::from_messages(
                            &g,
                            &parts.headers,
                            &bytes,
                            model,
                        )
                    } else {
                        None
                    },
                    identity: if principal.provider == "openai" {
                        provider_messages::Identity::read(&bytes, &payload, &parts.headers)
                    } else {
                        None
                    },
                    platform: principal.provider,
                    key: client.key,
                    peer,
                    headers: parts.headers,
                    estimate: bytes.len() as u64,
                    payload,
                };
                drop(bytes);
                return call.launch(g, slot, user_slot, &mut attempt).await;
            }
            Some(user_slot)
        } else {
            None
        };
        let platform = if forced || messages_target.is_some() {
            MessagesPlatform::Antigravity {
                target: messages_target,
                oauth_mode: super::messages::antigravity::mode(&payload),
            }
        } else {
            MessagesPlatform::Default
        };
        let session_tag = matches!(platform, MessagesPlatform::Default).then(|| {
            session::tag(
                &g.store.1,
                &payload,
                &parts.headers,
                peer,
                &client.principal.key,
            )
        });
        let (plan, mut auth) = plan_with_slot(
            &g,
            &client,
            &bytes,
            &payload,
            paid,
            cli_version.is_some(),
            &platform,
            session_tag.as_deref(),
            &mut pricing,
            None,
        )
        .await?;
        if paid && let Some(reply) = warmup(&plan, &bytes, &payload, model, cli_version.is_some()) {
            auth.finish(&g).await?;
            return Ok(reply);
        }
        let user_message = paid && queue::user_message(&payload);
        let outbound = match build_outbound(&plan, &mut auth, &parts.headers, payload, paid).await {
            Ok(outbound) => outbound,
            Err(error) => {
                auth.finish(&g).await?;
                return Err(error);
            }
        };
        if paid {
            let claim = super::messages::prepare(
                &g,
                &mut auth,
                &plan,
                &parts.headers,
                &outbound,
                bytes.len(),
                &mut pricing,
                None,
            )
            .await;
            if claim.as_ref().is_err_and(|e| e.1 == "INTERNAL_ERROR") {
                return Err(Error::storage());
            }
            let claim = match claim {
                Ok(claim) => claim,
                Err(e) => {
                    auth.finish(&g).await?;
                    return Err(e);
                }
            };
            // Detach before committing admission: cancellation during commit must
            // not leave a sending receipt for work no task owns.
            crate::settings::ops::system_logs::access::client_request_id(&claim.id);
            let id = claim.id.parse().expect("UUID is a valid header");
            let observer = attempt.take();
            let (head, early) = tokio::sync::oneshot::channel();
            let (client_lifetime, _connected) = tokio::sync::watch::channel(());
            let original = switch::Original {
                client_lifetime,
                user_message,
                session_tag,
                pricing_at: pricing.at,
                platform,
                cli: cli_version.is_some(),
                client,
                headers: parts.headers,
                bytes,
            };
            let outcome = tokio::spawn(super::slots::stream::inherit(async move {
                let _slot = slot;
                let _load = user_slot;
                let result = async {
                    auth.finish(&g).await?;
                    original
                        .forward(&g, plan, outbound, claim, head, observer.as_ref(), pricing)
                        .await
                }
                .await;
                match result {
                    Ok((response, retried)) => {
                        if let (Some(attempt), Some(status)) = (&observer, retried) {
                            attempt
                                .recovered(&g.store, response.status().as_u16(), status)
                                .await;
                        }
                        Ok(response)
                    }
                    Err(e) => {
                        if let Some(attempt) = &observer {
                            attempt.failed(&g.store, &e).await;
                        }
                        Err(e)
                    }
                }
            }));
            let mut res = match early.await {
                Ok(response) => response,
                Err(_) => outcome
                    .await
                    .unwrap_or_else(|_| Err(Error::storage()))
                    .into_response(),
            };
            res.headers_mut().insert("x-client-request-id", id);
            return Ok(res);
        }
        if let Some(binding) = &plan.route.session_binding {
            binding.bind(&mut auth.tx, &plan.route.account_id).await?;
        }
        auth.finish(&g).await?;
        let Outbound {
            headers: outbound,
            mut payload,
            ..
        } = outbound;
        let route = plan.route;
        payload.insert("model".into(), Value::String(route.model.clone()));
        for name in [
            "temperature",
            "top_p",
            "top_k",
            "stream",
            "stop_sequences",
            "stop",
            "max_tokens",
        ] {
            payload.remove(name);
        }
        if !route.passthrough {
            strip_empty_text_blocks(&mut payload);
        }
        // CountTokens checks eligibility but does not occupy an account concurrency slot.
        send(&g, route, outbound, payload).await
    }
    .await;
    if let (Some(a), Err(e)) = (&attempt, &result) {
        a.failed(&store, e).await;
    }
    result
}

pub(super) struct Outbound {
    pub(super) bedrock_cc: bool,
    pub(super) web_search: bool,
    pub(super) headers: HeaderMap,
    pub(super) payload: Map<String, Value>,
}

async fn local_web_search(
    plan: &Plan,
    auth: &mut usage::Authorized,
    payload: &Map<String, Value>,
    default: bool,
) -> Result<bool> {
    Ok(super::messages::web_search::only_tool(payload)
        && plan.route.web_search_override.unwrap_or(default)
        && crate::settings::web_search::active(&mut auth.tx).await?)
}

async fn build_outbound(
    plan: &Plan,
    auth: &mut usage::Authorized,
    headers: &HeaderMap,
    mut payload: Map<String, Value>,
    paid: bool,
) -> Result<Outbound> {
    let features = if paid {
        crate::model_channels::messages_features(&mut auth.tx, plan.ingress_group.as_deref())
            .await?
    } else {
        Default::default()
    };
    if paid && local_web_search(plan, auth, &payload, features.web_search).await? {
        return Ok(Outbound {
            web_search: true,
            bedrock_cc: false,
            headers: HeaderMap::new(),
            payload,
        });
    }
    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("model is required"))?;
    let policy_model = if paid {
        plan.channel_model
            .as_deref()
            .unwrap_or_else(|| plan.policy_model(model))
    } else {
        &plan.route.model
    };
    let mut headers = std::borrow::Cow::Borrowed(headers);
    let policy_model = policy_model.to_owned();
    if features.bedrock_cc {
        bedrock_cc::apply(headers.to_mut(), &mut payload, &policy_model);
    }
    let mut beta = headers
        .get("anthropic-beta")
        .filter(|h| !h.is_empty())
        .cloned();
    let oauth = plan.route.direct_oauth.as_ref();
    if oauth.is_some() {
        beta = Some(dispatch::anthropic_oauth::DirectOAuth::beta_header(
            beta.as_ref(),
        ));
    }
    if plan.route.is_bedrock() {
        let policy = crate::settings::beta::load(&mut auth.tx).await?;
        let evaluate = |header: &axum::http::HeaderValue| {
            policy
                .direct("bedrock", header, &plan.route.model, true)
                .map_err(|message| Error::new(400, "invalid_request_error", &message))
        };
        if let Some(raw) = &beta {
            evaluate(raw)?;
        }
        let capabilities = plan.route.profile_meter.unwrap_or(&plan.route.model);
        let tokens = bedrock_cc::invoke_beta(beta.as_ref(), &payload, capabilities);
        beta = Some(evaluate(&tokens)?);
        bedrock_cc::prepare_invoke(&mut payload, capabilities, beta.as_ref());
    } else if !plan.route.passthrough
        && let Some(header) = &beta
    {
        let policy = crate::settings::beta::load(&mut auth.tx)
            .await
            .unwrap_or_default();
        match policy.direct(
            if oauth.is_some() { "oauth" } else { "apikey" },
            header,
            if plan.route.is_vertex() {
                &plan.route.model
            } else {
                &policy_model
            },
            paid,
        ) {
            Ok(filtered) => beta = Some(filtered),
            Err(message) => {
                return Err(Error::new(400, "invalid_request_error", &message));
            }
        }
    }
    let mut outbound = plan.route.request_headers(&headers, beta);
    if plan.route.antigravity_model.is_none() && !plan.route.is_bedrock() {
        strip_deferred_tool_cache_control(&mut payload);
    }
    if paid && oauth.is_some_and(|account| account.inject_hour) {
        super::messages::cache_ttl::inject_hour(&mut payload);
    }
    if plan.route.passthrough || plan.route.is_vertex() || plan.route.is_bedrock() || !paid {
        sanitize_beta_fields(&outbound, &mut payload);
    }
    if paid && plan.route.passthrough {
        // Settlement needs the provider's JSON usage in an uncompressed representation.
        outbound.insert(
            header::ACCEPT_ENCODING,
            axum::http::HeaderValue::from_static("identity"),
        );
    }
    Ok(Outbound {
        web_search: false,
        bedrock_cc: features.bedrock_cc || plan.route.is_bedrock(),
        headers: outbound,
        payload,
    })
}

fn warmup(
    plan: &Plan,
    bytes: &[u8],
    payload: &Map<String, Value>,
    model: &str,
    cli: bool,
) -> Option<Response> {
    if plan.route.intercept_warmup
        && let Some(probe) = super::warmup::detect(bytes, payload, plan.policy_model(model), cli)
    {
        let reply = probe.reply(
            plan.policy_model(model),
            payload.get("stream").and_then(Value::as_bool) == Some(true),
        );
        return Some(reply);
    }
    None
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

fn strip_deferred_tool_cache_control(payload: &mut Map<String, Value>) {
    let Some(tools) = payload.get_mut("tools").and_then(Value::as_array_mut) else {
        return;
    };
    for tool in tools.iter_mut().filter_map(Value::as_object_mut) {
        let deferred = tool.get("defer_loading").and_then(Value::as_bool) == Some(true)
            || tool
                .get("custom")
                .and_then(|custom| custom.get("defer_loading"))
                .and_then(Value::as_bool)
                == Some(true);
        if deferred {
            tool.remove("cache_control");
        }
    }
}

pub(super) struct Plan {
    profit_gate: Option<crate::accounts::profit_control::Gate>,
    account_slot: Option<crate::load::Lease>,
    pub(super) ranked_price: Option<super::profit::UserPrice>,
    ingress_group: Option<String>,
    pub route: Route,
    pub forwarded: Option<String>,
    pub channel_model: Option<String>,
}
impl Plan {
    pub(super) fn policy_model<'a>(&'a self, original: &'a str) -> &'a str {
        self.forwarded.as_deref().unwrap_or(original)
    }
}

enum MessagesPlatform {
    Default,
    Antigravity {
        target: Option<routing::Target>,
        oauth_mode: Option<dispatch::gemini::MessagesMode>,
    },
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

enum Selection {
    Ready(Box<Plan>),
    Refresh(Box<dispatch::gemini::Account>),
    RefreshAnthropic(dispatch::anthropic_oauth::Renewal),
    CommitRpm(Result<()>),
}

impl Selection {
    async fn check_billing(
        g: &Gateway,
        auth: &mut usage::Authorized,
        platform: &str,
        count_request: bool,
    ) -> Result<Option<Self>> {
        if g.store.8.simple_mode {
            eligibility::simple_windows(g, auth)?;
            return Ok(None);
        }
        let rpm = eligibility::evaluate(auth, g.openai.dispatch.reserve, platform, g.zone, count_request)
            .await?;
        Ok(rpm.pending_commit().map(Self::CommitRpm))
    }
}

struct RetrySelection<'a> {
    previous_account: &'a str,
    excluded: &'a [String],
    claim: &'a super::messages::Claim,
    last_rejection: &'a mut Option<Error>,
    sender: &'a mut tokio::sync::oneshot::Sender<Response>,
}

// Keep queue waits outside the writer transaction. Re-read credentials, routing, and
// prices after waking before admitting any billable work.
#[allow(clippy::too_many_arguments)]
async fn plan_with_slot(
    g: &Gateway,
    client: &RequestKey,
    bytes: &[u8],
    payload: &Map<String, Value>,
    paid: bool,
    cli: bool,
    platform: &MessagesPlatform,
    session_tag: Option<&[u8]>,
    pricing: &mut MessagesPricing,
    mut retry: Option<RetrySelection<'_>>,
) -> Result<(Plan, usage::Authorized)> {
    let model = payload["model"].as_str().ok_or_else(Error::storage)?;
    let mut lookups = 0;
    let mut wait = super::slots::AccountWait::new();
    let mut queued_gate = None;
    let mut allow_refresh = true;
    let mut count_request = retry.is_none();
    loop {
        let mut auth = client.authorize(g, true).await?;
        if let Some(gate) = queued_gate.take()
            && let Some(id) = wait.release_overpriced(&mut auth.tx, &gate).await?
        {
            super::profit::record_veto(&mut pricing.vetoes, id)?;
        }
        let selected = match platform {
            MessagesPlatform::Antigravity { target, oauth_mode } => {
                antigravity::messages_plan(
                    g,
                    &mut auth,
                    model,
                    target.as_ref(),
                    cli,
                    *oauth_mode,
                    allow_refresh,
                    count_request,
                    pricing,
                    retry.as_mut().map(|r| antigravity::AccountRetry {
                        previous_account: r.previous_account,
                        excluded: r.excluded,
                        claim: r.claim,
                        last_rejection: r.last_rejection,
                        same_account_only: false,
                    }),
                    wait.held_id(),
                )
                .await
            }
            MessagesPlatform::Default => {
                plan(
                    g,
                    &mut auth,
                    model,
                    session_tag,
                    paid,
                    cli,
                    pricing,
                    retry.as_mut(),
                    count_request,
                    allow_refresh,
                )
                .await
            }
        };
        count_request = false;
        let mut selected = match selected {
            Ok(Selection::Ready(plan)) => *plan,
            Ok(Selection::CommitRpm(result)) => {
                auth.tx.commit().await?;
                result?;
                continue;
            }
            Ok(Selection::RefreshAnthropic(renewal)) => {
                // Rotation commits its lease before contacting the provider. A concurrent
                // rotation or a failed refresh requires fresh authorization and selection.
                allow_refresh = false;
                let _ = renewal.refresh(&g.store, auth.tx).await;
                continue;
            }
            Ok(Selection::Refresh(account)) => {
                auth.tx.rollback().await?;
                allow_refresh = false;
                account
                    .refresh_for_messages(&g.store)
                    .await
                    .map_err(|_| Error::storage())?;
                continue;
            }
            Err(e) => {
                if e.1 != "INTERNAL_ERROR" {
                    auth.finish(g).await?;
                }
                return Err(e);
            }
        };
        if paid && bedrock_profile::needs_lookup(&selected.route) {
            let profiles = &g.openai.dispatch.profiles;
            selected.route.profile_meter = profiles.get(&selected.route);
            if selected.route.profile_meter.is_none()
                && warmup(&selected, bytes, payload, model, cli).is_none()
            {
                let features = crate::model_channels::messages_features(
                    &mut auth.tx,
                    selected.ingress_group.as_deref(),
                )
                .await?;
                if !local_web_search(&selected, &mut auth, payload, features.web_search).await? {
                    auth.tx.commit().await?;
                    if lookups >= 3 {
                        return Err(capacity());
                    }
                    lookups += 1;
                    profiles.fetch(&g.openai.dispatch, &selected.route).await?;
                    continue;
                }
            }
        }
        if paid {
            match wait
                .select(g, &mut auth.tx, &selected.route.account_id)
                .await?
            {
                Ok(slot) => selected.account_slot = Some(slot),
                Err(capacity) => {
                    auth.tx.rollback().await?;
                    queued_gate = selected.profit_gate.take();
                    let waiting = wait.wait(g, &selected.route.account_id, capacity, false);
                    if let Some(retry) = retry.as_mut() {
                        tokio::select! {
                            biased;
                            _ = retry.sender.closed() => return Err(Error::new(499, "api_error", "Client disconnected")),
                            result = waiting => result?,
                        }
                    } else {
                        waiting.await?;
                    }
                    continue;
                }
            }
        }
        crate::settings::ops::system_logs::access::selected(
            &selected.route.account_id,
            if selected.route.antigravity_model.is_some() {
                "antigravity"
            } else {
                "anthropic"
            },
            model,
            &selected.route.model,
            if paid {
                "/v1/messages"
            } else {
                "/v1/messages/count_tokens"
            },
        );
        return Ok((selected, auth));
    }
}
#[allow(clippy::too_many_arguments)]
async fn plan(
    g: &Gateway,
    auth: &mut usage::Authorized,
    public_model: &str,
    session_tag: Option<&[u8]>,
    paid: bool,
    cli: bool,
    pricing: &mut MessagesPricing,
    retry: Option<&mut RetrySelection<'_>>,
    count_request: bool,
    allow_refresh: bool,
) -> Result<Selection> {
    let forwarded = auth.row.forwarded_model(public_model)?;
    let effective = forwarded.as_deref().unwrap_or(public_model);
    if dispatch::retired(effective) {
        return Err(invalid(
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    let platform = auth.row.group_platform.clone().unwrap_or_default();
    let multiple = auth.row.bound_groups()?.len() > 1;
    let ranked = paid && multiple;
    if let Some(commit) = Selection::check_billing(g, auth, &platform, count_request).await? {
        return Ok(commit);
    }
    let row = &auth.row;
    if !ranked && !row.messages_policy(paid)? {
        return Err(capacity());
    }
    let mut source_config = None;
    if row.group_id.is_some() {
        let config: Value =
            serde_json::from_str(row.group_config.as_deref().ok_or_else(Error::storage)?)?;
        if platform != "anthropic" {
            return Err(capacity());
        }
        source_config = Some(config);
    }
    native::Request {
        session_tag,
        effective,
        forwarded: forwarded.as_deref(),
        source_config: source_config.as_ref(),
        allow_refresh,
        paid,
        cli,
    }
    .schedule(g, auth, pricing, retry, ranked)
    .await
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

async fn send(
    g: &Gateway,
    route: Route,
    mut outbound: HeaderMap,
    mut payload: Map<String, Value>,
) -> Result<Response> {
    let client = g.openai.dispatch.anthropic_client(&route).await?;
    if route.is_vertex() {
        route
            .authorize_vertex(&g.store, &mut outbound)
            .await
            .map_err(|_| Error::new(502, "upstream_error", "Failed to get access token"))?;
        payload.insert("anthropic_version".into(), "vertex-2023-10-16".into());
    }
    let request = |body| {
        client
            .post(route.destination.url.clone())
            .timeout(Duration::from_secs(30))
            .headers(outbound.clone())
            .body(body)
            .send()
    };
    let mut resp = request(serde_json::to_vec(&payload)?)
        .await
        .map_err(|_| Error::new(502, "upstream_error", "Request failed"))?;
    let mut first_body = None;
    if !route.passthrough && resp.status().as_u16() == 400 {
        let bytes = response::read(&mut resp, g.store.8.response_read_limit())
            .await
            .map_err(|e| e.with_upstream_status(resp.status().as_u16()))?;
        first_body = Some(bytes);
        if rectify::applies(
            &g.store,
            &route.model,
            first_body.as_deref().unwrap_or_default(),
        )
        .await
        {
            rectify::filter(&mut payload);
            if let Ok(retry) = request(serde_json::to_vec(&payload)?).await {
                resp = retry;
                first_body = None;
            }
        }
    }
    let status = resp.status();
    let needs_body = !status.is_success()
        && crate::accounts::cooldown::needs_body(&route, status.as_u16(), resp.headers());
    if !status.is_success() && !needs_body {
        crate::accounts::cooldown::observe(&g.store, &route, status.as_u16(), resp.headers(), &[])
            .await
            .map_err(|_| Error::storage())?;
    }
    let bytes = match first_body {
        Some(bytes) => bytes,
        None => response::read(&mut resp, g.store.8.response_read_limit())
            .await
            .map_err(|e| e.with_upstream_status(resp.status().as_u16()))?,
    };
    if !status.is_success() {
        if needs_body {
            crate::accounts::cooldown::observe(
                &g.store,
                &route,
                status.as_u16(),
                resp.headers(),
                &bytes,
            )
            .await
            .map_err(|_| Error::storage())?;
        }
        if route.passthrough && status.as_u16() == 404 && response::missing_endpoint(&bytes) {
            return Err(Error::new(
                404,
                "not_found_error",
                "count_tokens endpoint is not supported by upstream",
            )
            .with_upstream_status(404));
        }
        let msg = match status.as_u16() {
            429 => "Rate limit exceeded",
            529 => "Service overloaded",
            _ => "Upstream request failed",
        };
        return Err(Error::new(
            if status.is_redirection() {
                502
            } else {
                status.as_u16()
            },
            "upstream_error",
            msg,
        )
        .with_upstream_status(status.as_u16()));
    }
    if (route.direct_oauth.is_some() || route.is_vertex()) && !route.can_return_error_body(&bytes) {
        return Err(Error::new(
            502,
            "upstream_error",
            "Invalid upstream response",
        ));
    }
    if route.passthrough {
        let mut headers =
            dispatch::passthrough::response_headers(resp.headers(), &g.store.8.response_headers);
        dispatch::passthrough::remove_private_headers(&mut headers, |s| {
            route.echoes_transport_secret(s)
        });
        let mut response = Response::new(bytes.into());
        *response.status_mut() = status;
        *response.headers_mut() = headers;
        return Ok(response);
    }
    Ok((
        status,
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::CONTENT_TYPE, "application/json"),
        ],
        bytes,
    )
        .into_response())
}
