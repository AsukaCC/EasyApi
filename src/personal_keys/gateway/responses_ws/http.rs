//! POST /responses uses bearer-authenticated HTTP independently of the WS pool.
mod buffered;
mod anthropic_chat;
mod chat;
mod chat_bridge;
mod compact;
pub(in crate::personal_keys::gateway) use compact::Compact;
pub(super) mod alpha_search;
mod dispatch;
pub(super) mod embeddings;
pub(super) mod encrypted;
pub(super) mod grok;
pub(in crate::personal_keys::gateway) mod systemone;
pub(super) use grok::standalone as grok_standalone;
pub(super) mod messages_session;
pub(super) mod oauth;
mod opencode_session;
pub(in crate::personal_keys::gateway) mod provider_messages;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Inbound {
    VoiceHttp,
    Chat,
    AlphaSearch,
    GrokSearch(grok_standalone::Kind),
    Embeddings,
    SystemOne,
    Responses,
    Messages,
}
impl Inbound {
    pub(super) fn supports_simple_billing(self) -> bool {
        self.uses_group_scheduler() || matches!(self, Self::VoiceHttp | Self::GrokSearch(_))
    }

    pub(super) fn uses_group_scheduler(self) -> bool {
        matches!(
            self,
            Self::Responses | Self::Chat | Self::Messages | Self::Embeddings | Self::AlphaSearch
        )
    }
}
mod parameters;
pub(super) use parameters::codex_dialect;
pub(in crate::personal_keys::gateway) mod rejection;
mod repair;

pub(super) fn compaction_trigger(item: &Value) -> bool {
    item["type"] == "compaction_trigger"
}

mod response_input;
pub(super) use response_input::{ToolNames, client_tool};
pub(super) use stream::Restorer;
mod stream;
use super::super::{
    Error, Result,
    count::response,
    error_events::{Attempt, Endpoint},
    messages::{self, Admission, Claim},
    usage,
};
use super::{Gateway, paid};
use crate::accounts::dispatch::{passthrough, retired};
use crate::settings::ops::system_logs::access::timings;
use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

pub(super) fn model_limits(account: &super::Account) -> Result<super::super::tariff::Limits> {
    if account.platform == "minimax" && account.model.eq_ignore_ascii_case("minimax-m3") {
        return Ok(super::super::tariff::Limits {
            input: 1_048_576,
            output: 512_000,
            context: Some(1_048_576),
        });
    }
    if account.platform == "opencode_go"
        && !account.opencode_go_plan
        && account.model.eq_ignore_ascii_case("minimax-m3")
    {
        return Ok(super::super::tariff::Limits {
            input: 512_000,
            output: 128_000,
            context: Some(512_000),
        });
    }
    super::Tariff::responses(&account.model)
        .or_else(|| {
            crate::accounts::is_cn_or_opencode(account.platform)
                .then_some(super::Tariff::ProviderText)
        })
        .and_then(super::Tariff::limits)
        .ok_or_else(super::invalid)
}

fn invalid(text: &str) -> Error {
    Error::new(400, "invalid_request_error", text)
}
pub(super) fn unavailable() -> Error {
    Error::new(
        503,
        "api_error",
        "No available accounts for this Responses request",
    )
}
fn upstream() -> Error {
    Error::new(502, "upstream_error", "Upstream request failed")
}
pub(in crate::personal_keys::gateway) fn reply(error: Error) -> Response {
    let mut response = (
        StatusCode::from_u16(error.0).expect("valid status"),
        [(header::CACHE_CONTROL, "no-store")],
        Json(error.responses_body()),
    )
        .into_response();
    if let Some(value) = error.3 {
        response.headers_mut().insert(header::RETRY_AFTER, *value);
    }
    response
}

pub(in crate::personal_keys::gateway) async fn ingress(
    State(mut g): State<Gateway>,
    req: Request,
) -> Response {
    use super::super::slots::stream::{Wire, respond};
    g.store.pin_gateway_policy();
    let native = req.uri().path() == "/v1/systemone";
    let wire = if matches!(
        req.uri().path(),
        "/v1/chat/completions" | "/chat/completions"
    ) {
        Wire::Chat
    } else {
        Wire::Responses
    };
    respond(wire, g.store.8.concurrency_ping(), async move {
        let mut attempt = None;
        let store = g.store.clone();
        match process(g, req, &mut attempt).await {
            Ok(res) => res,
            Err(error) => {
                if let Some(a) = attempt {
                    a.failed(&store, &error).await;
                }
                if native {
                    error.into_response()
                } else {
                    reply(error)
                }
            }
        }
    })
    .await
}

fn validate_previous(value: &Value) -> Result<()> {
    if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(());
    }
    Err(invalid(if message_id(value) {
        "previous_response_id must be a response.id (resp_*), not a message id"
    } else {
        "previous_response_id is only supported on Responses WebSocket v2"
    }))
}

pub(super) fn message_id(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|s| s.trim().split_once('_'))
        .is_some_and(|(prefix, suffix)| {
            ["msg", "message", "item", "chatcmpl"]
                .iter()
                .any(|p| prefix.eq_ignore_ascii_case(p))
                && (1..=256).contains(&suffix.len())
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

async fn process(g: Gateway, req: Request, attempt: &mut Option<Attempt>) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let chat = matches!(
        parts.uri.path(),
        "/v1/chat/completions" | "/chat/completions"
    );
    let embeddings = matches!(parts.uri.path(), "/v1/embeddings" | "/embeddings");
    let search = matches!(
        parts.uri.path(),
        "/alpha/search" | "/v1/alpha/search" | "/backend-api/codex/alpha/search"
    );
    let grok_kind = grok_standalone::Kind::from_path(parts.uri.path());
    let native = parts.uri.path() == "/v1/systemone";
    let standalone = native || search || embeddings || grok_kind.is_some();
    let inbound = if let Some(kind) = grok_kind {
        Inbound::GrokSearch(kind)
    } else if search {
        Inbound::AlphaSearch
    } else if native {
        Inbound::SystemOne
    } else if embeddings {
        Inbound::Embeddings
    } else if chat {
        Inbound::Chat
    } else {
        Inbound::Responses
    };
    let protocol = if chat {
        "chat_completions"
    } else {
        "responses"
    };
    let compact = if chat || standalone {
        Ok(None)
    } else {
        Compact::explicit(parts.uri.path())
    };
    let endpoint = if native {
        Endpoint::Media("/v1/systemone")
    } else if let Some(kind) = grok_kind {
        Endpoint::Media(kind.endpoint(!parts.uri.path().starts_with("/v1/")))
    } else if search {
        Endpoint::AlphaSearch
    } else if embeddings {
        Endpoint::Embeddings
    } else if chat {
        Endpoint::ChatHttp
    } else if matches!(compact, Ok(Some(_))) {
        Endpoint::CompactHttp
    } else {
        Endpoint::ResponsesHttp
    };
    let (key, peer, mut auth) = g
        .authenticate(
            &parts,
            !(inbound.supports_simple_billing() && g.store.8.simple_mode),
            Some((attempt, endpoint)),
        )
        .await?;
    let protocol_route = if standalone {
        None
    } else {
        super::super::count::routing::Route::for_key(&auth.row, protocol)?
    };
    if native && auth.row.group_id.is_none() {
        return Err(Error::new(401, "authentication_error", "Invalid API key"));
    }
    let embedding_route = embeddings.then(|| embeddings::Route::for_key(&auth.row));
    let native_forwarding = native.then(|| auth.row.model_forwarding.clone()).flatten();
    let allows_images = auth.row.allows_images;
    let possible_grok = matches!(auth.row.group_platform.as_deref(), Some("grok"));
    let mut principal = super::super::ingress::ModerationPrincipal::from(&auth.row);
    let search_route = if search && principal.provider == "openai" {
        Some(auth.row.forwarding_rules()?)
    } else {
        None
    };
    let cap = auth.row.owner_concurrency;
    let search_model = if grok_kind.is_some() {
        Some(crate::settings::grok::default_text(&mut auth.tx).await?)
    } else {
        None
    };
    auth.finish(&g).await?;
    let embedding_route = embedding_route.transpose()?;
    if let Some(kind) = grok_kind {
        kind.require_group(&principal.provider)?;
    }
    if search {
        alpha_search::require_openai(&principal.provider)?;
    }
    let handler_start = Instant::now();
    let mut compact = compact?;
    let slot = g.openai
        .dispatch
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| unavailable())?;
    let limit = g.store.8.max_body_size.unwrap_or(256 << 20);
    let text_route = native || embeddings || search;
    let limit = if text_route {
        limit.min(g.store.8.text_max_body_size.unwrap_or(32 << 20))
    } else {
        limit
    };
    let (bytes, slot) = if text_route {
        super::super::encoded_body::read(
            body,
            parts.headers.get(header::CONTENT_ENCODING),
            limit,
            limit,
            slot,
        )
        .await?
    } else {
        let bytes = tokio::time::timeout(Duration::from_secs(30), to_bytes(body, limit))
            .await
            .map_err(|_| Error::new(408, "invalid_request_error", "Request body read timeout"))?
            .map_err(|e| {
                if std::error::Error::source(&e)
                    .is_some_and(|s| s.is::<http_body_util::LengthLimitError>())
                {
                    let size = if limit >= 1 << 20 {
                        format!("{}MB", limit >> 20)
                    } else {
                        format!("{limit}B")
                    };
                    Error::new(
                        413,
                        "invalid_request_error",
                        &format!("Request body too large, limit is {size}"),
                    )
                } else {
                    invalid("Failed to read request body")
                }
            })?;
        (bytes, slot)
    };
    let bytes = super::super::json_body::normalize(bytes, limit)?;
    if bytes.is_empty() {
        return Err(invalid("Request body is empty"));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| invalid("Request body must be valid UTF-8 JSON. Send UTF-8 encoded bytes."))?;
    let native_request = if native {
        Some(systemone::prepare(&g, &principal, native_forwarding.as_deref(), text, &bytes).await?)
    } else {
        None
    };
    let mut value: Value = match &native_request {
        Some(request) => request.receipt_payload(),
        None => serde_json::from_str(text).map_err(|_| invalid("Failed to parse request body"))?,
    };
    let grok_search = grok_kind
        .map(|kind| {
            grok_standalone::Search::parse(
                &value,
                kind.endpoint(!parts.uri.path().starts_with("/v1/")),
            )
        })
        .transpose()?;
    let model = if let Some(model) = search_model {
        model
    } else {
        value["model"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| invalid("model is required"))?
            .to_owned()
    };
    let model = if search {
        model.trim().to_owned()
    } else {
        model
    };
    let mut audited_model = if let Some(rules) = search_route {
        let forwarded = crate::groups::forwarded_model(&rules, &model).unwrap_or(&model);
        principal.resolved_platform = Some("openai");
        Some(forwarded.trim().to_owned())
    } else if let Some(route) = embedding_route {
        Some(route.audit_model(&principal, &model)?)
    } else if !standalone {
        Some(model.clone())
    } else {
        None
    };
    if let Some(route) = protocol_route {
        let mut db = g.store.0.acquire().await?;
        if let Some(target) = route
            .resolve(&g, &mut db, &model, protocol, attempt.as_mut())
            .await?
        {
            if let Some(observer) = attempt {
                observer.http_platform = Some(target.platform.into());
            }
            principal.resolved_platform = Some(target.platform);
            audited_model = Some(target.model);
        }
    }
    let possible_grok = principal
        .resolved_platform
        .map_or(possible_grok, |platform| platform == "grok");
    let audit_model = audited_model.as_deref().unwrap_or(&model);
    if retired(audit_model) {
        return Err(Error::new(
            400,
            "model_retired",
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    let trigger = !standalone
        && !chat
        && value["input"]
            .as_array()
            .is_some_and(|items| items.iter().any(compaction_trigger));
    let stream = value.get("stream");
    if compact.is_none() && trigger && stream.and_then(Value::as_bool) != Some(true) {
        compact = Some(Compact::promoted(stream));
    }
    let streaming = stream
        .filter(|_| !standalone && compact.is_none())
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| invalid("invalid stream field type"))
        })
        .transpose()?
        .unwrap_or(false);
    if let Some(a) = attempt {
        a.identify(&model, streaming);
    }
    if chat
        && audit_model
            .trim()
            .to_ascii_lowercase()
            .starts_with("gpt-image-")
    {
        return Err(invalid(
            "This model is not supported on the Chat Completions endpoint",
        ));
    }
    if !standalone && !chat {
        validate_previous(&value["previous_response_id"])?;
    }
    let body = value
        .as_object_mut()
        .ok_or_else(|| invalid("model is required"))?;
    use crate::settings::risk_control::Body;
    let audit;
    let (audit_path, audit_body) = if let Some(search) = &grok_search {
        audit = json!({"messages":[{"role":"user","content":search.query()}]});
        (
            parts.uri.path(),
            Body::Chat(audit.as_object().expect("chat audit payload")),
        )
    } else if let Some(parsed) = &native_request {
        (parts.uri.path(), Body::SystemOne(&parsed.audit_text))
    } else if search {
        (parts.uri.path(), Body::AlphaSearch(&*body))
    } else if embeddings {
        (parts.uri.path(), Body::Embeddings(&*body))
    } else if chat {
        (parts.uri.path(), Body::Chat(&*body))
    } else {
        (
            if endpoint == Endpoint::CompactHttp {
                "/v1/responses/compact"
            } else {
                "/v1/responses"
            },
            Body::Responses(&*body),
        )
    };
    let mut admission = super::RequestAdmission::from(principal);
    if grok_search.is_some() {
        // The source counts a valid search before content moderation. Keep that
        // admission across scheduling retries while rechecking the current key.
        let simple = g.store.8.simple_mode;
        let mut auth = usage::authorize(&g, key, peer, !simple, true).await?;
        if let Some(restart) = admission
            .check(&g, &mut auth, "grok", simple, false)
            .await?
        {
            restart.apply(&g, auth).await?;
        } else {
            auth.finish(&g).await?;
        }
    }
    let principal = &admission.principal;
    principal
        .check(&g, audit_path, audit_model, audit_body)
        .await?;
    if compact.is_some() {
        Compact::normalize(body);
    }
    let image_slot =
        if inbound == Inbound::Responses && super::image_intent::routed(body, audit_model) {
            if !allows_images {
                return Err(super::image_intent::denied());
            }
            g.image_limiter.acquire().await?
        } else {
            None
        };
    let native_compaction_v2 = streaming && trigger;
    let grok_compact_route =
        compact.is_some() && principal.resolved_platform.unwrap_or(&principal.provider) == "grok";
    let normalize_limits =
        !chat && !g.store.8.force_codex_cli && !parameters::codex_dialect(&parts.headers);
    let input = body.get("input").unwrap_or(&Value::Null);
    let sanitized_input = if standalone || chat {
        None
    } else {
        repair::strip_empty_images(input)
    };
    let effective_input = sanitized_input.as_ref().unwrap_or(input);
    let schemas = if !standalone && !chat {
        super::tool_schema::Repairs::read(&bytes, body)
    } else {
        Default::default()
    };
    let mut needs_lite = false;
    let (max, requires_grok) = if let Some(request) = &native_request {
        (Some(request.estimated_output), false)
    } else if standalone {
        (Some(1), false)
    } else if chat && (body.contains_key("messages") || !body.contains_key("input")) {
        match chat::validate(body, false) {
            Ok(max) => (max, false),
            Err(_) if possible_grok => (chat::validate(body, true)?, true),
            Err(error) => return Err(error),
        }
    } else {
        let validate = |fields: &Map<String, Value>, input: &Value| {
            validate_text(
                fields,
                input,
                native_compaction_v2 || compact.is_some(),
                normalize_limits,
                !chat && !native_compaction_v2 && compact.is_none(),
                possible_grok && !chat && compact.is_none(),
            )
        };
        match validate(body, effective_input) {
            Err(_) if grok_compact_route => {
                let compact_input = grok::compact::input(effective_input.clone())?;
                let (max, _) =
                    validate_text(body, &compact_input, true, normalize_limits, true, true)?;
                (max, true)
            }
            Err(_)
                if !chat && (super::lite::header(&parts.headers) || super::lite::marked(body)) =>
            {
                let mut fields = schemas
                    .apply(body, "openai")
                    .unwrap_or_else(|| body.clone());
                if let Some(input) = &sanitized_input {
                    let repaired = fields.get("input").and_then(repair::strip_empty_images);
                    fields.insert("input".into(), repaired.unwrap_or_else(|| input.clone()));
                }
                super::lite::normalize(&mut fields)
                    .map_err(|reason| super::lite::http_error(&reason, true))?;
                needs_lite = true;
                validate(&fields, fields.get("input").unwrap_or(&Value::Null))?
            }
            result => result?,
        }
    };
    let call = dispatch::Call {
        retry_after_cap: g.store.8.retry_after_max_seconds,
        needs_lite,
        schemas,
        admission: super::RequestAdmission {
            openai_session: if search {
                alpha_search::search_session(&g, &parts.headers, text)
            } else if !standalone
                && principal.resolved_platform.unwrap_or(&principal.provider) == "openai"
            {
                super::Session::from_routed_request(
                    &g,
                    &parts.headers,
                    text,
                    audited_model.as_deref().filter(|routed| *routed != model),
                )
            } else {
                None
            },
            audited_model,
            ..admission
        },
        grok_search,
        continuation: None,
        messages_identity: None,
        search_query: parts.uri.query().filter(|_| search).map(str::to_owned),
        inbound,
        pricing: crate::personal_keys::gateway::profit::RequestPricing::now(),
        key: key.to_owned(),
        peer,
        headers: parts.headers,
        model,
        original: std::mem::take(body),
        original_wire_bytes: native_request
            .map(|r| r.wire)
            .or_else(|| embeddings.then(|| bytes.clone())),
        normalize_limits,
        requires_grok,
        sanitized_input,
        max,
        streaming,
        native_compaction_v2,
        compact,
        semantic_ttft: streaming && crate::settings::read_semantic_ttft(&g.store).await?,
        estimate: if native {
            bytes.len() as u64 / 4
        } else {
            bytes.len() as u64
        },
    };
    drop(bytes);
    if streaming {
        super::super::slots::stream::streaming(&call.model)
    }
    timings::begin_routing(handler_start);
    let user_slot = super::super::slots::user(
        &g,
        &call.admission.principal.owner,
        &call.admission.principal.key,
        cap,
    )
    .await?;
    launch(g, call, slot, user_slot, image_slot, attempt).await
}

async fn launch(
    g: Gateway,
    mut call: dispatch::Call,
    slot: tokio::sync::OwnedSemaphorePermit,
    user_slot: crate::personal_keys::gateway::slots::UserSlot,
    image_slot: Option<tokio::sync::OwnedSemaphorePermit>,
    attempt: &mut Option<Attempt>,
) -> Result<Response> {
    let messages = matches!(call.inbound, Inbound::Messages | Inbound::SystemOne);
    let (first, auth) = call.prepare(&g, &[], None, None, None).await?;
    let (head, early) = oneshot::channel();
    crate::settings::ops::system_logs::access::client_request_id(&first.claim.id);
    let id = first.claim.id.parse().expect("UUID header");
    if let Some(a) = attempt {
        a.http_platform = Some(first.claim.platform.to_owned());
    }
    let observer = attempt.take();
    let worker = tokio::spawn(super::super::slots::stream::inherit(async move {
        let _slot = slot;
        let _user = user_slot;
        let _image = image_slot;
        let result = async {
            auth.finish(&g).await?;
            call.forward(&g, first, head, observer.as_ref()).await
        }
        .await;
        match result {
            Ok(response) => Ok(response),
            Err(error) => {
                if let Some(observer) = observer {
                    observer.failed(&g.store, &error).await;
                }
                Err(error)
            }
        }
    }));
    let mut res = match early.await {
        Ok(response) => response,
        Err(_) => worker
            .await
            .unwrap_or_else(|_| Err(Error::storage()))
            .unwrap_or_else(|e| {
                if messages {
                    e.into_response()
                } else {
                    reply(e)
                }
            }),
    };
    res.headers_mut().insert("x-client-request-id", id);
    Ok(res)
}

fn validate_text(
    body: &Map<String, Value>,
    input: &Value,
    allow_trigger: bool,
    normalize_limits: bool,
    client_tools: bool,
    possible_grok: bool,
) -> Result<(Option<u64>, bool)> {
    let supported = body.keys().all(|k| {
        super::codex_adapter::codex_option(k)
            || client_tools && k == "size" && super::image_intent::hosted(body).is_some()
            || possible_grok && grok::additional_parameter(k)
            || matches!(
                k.as_str(),
                "model"
                    | "input"
                    | "stream"
                    | "store"
                    | "instructions"
                    | "prompt_cache_retention"
                    | "max_output_tokens"
                    | "reasoning"
                    | "reasoning_effort"
                    | "metadata"
                    | "client_metadata"
                    | "text"
                    | "temperature"
                    | "logprobs"
                    | "top_logprobs"
                    | "top_p"
                    | "tools"
                    | "tool_choice"
                    | "functions"
                    | "function_call"
                    | "include"
                    | "stream_options"
                    | "parallel_tool_calls"
                    | "truncation"
                    | "previous_response_id"
                    | "service_tier"
                    | "user"
                    | "prompt_cache_key"
            )
    });
    let extended_input = !repair::valid_input(input, allow_trigger, client_tools, false);
    if !supported
        || body
            .get("client_metadata")
            .is_some_and(|v| !v.is_object() && !v.is_null())
        || extended_input
            && !(possible_grok
                && client_tools
                && repair::valid_input(input, allow_trigger, client_tools, true))
        || body.get("tools").is_some_and(|v| {
            !v.is_null()
                && !v.as_array().is_some_and(|tools| {
                    tools.iter().all(|t| {
                        response_input::client_tool(
                            t,
                            client_tools || allow_trigger && t["type"] == "namespace",
                        ) || client_tools && t["type"] == "image_generation"
                            || possible_grok
                                && client_tools
                                && super::super::grok_search::declaration(t)
                    })
                })
        })
    {
        return Err(Error::new(
            503,
            "billing_service_error",
            "No verified billing policy for this request",
        ));
    }
    let max = body
        .get("max_output_tokens")
        .or_else(|| body.get("max_tokens").filter(|_| normalize_limits))
        .map(|v| {
            v.as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| invalid("Invalid max_output_tokens"))
        })
        .transpose()?;
    let requires_grok = extended_input
        || possible_grok && client_tools && grok::tools::has_images(input)
        || body.keys().any(|k| grok::additional_parameter(k))
        || body
            .get("tools")
            .and_then(Value::as_array)
            .is_some_and(|tools| tools.iter().any(super::super::grok_search::declaration))
        || body
            .get("tool_choice")
            .is_some_and(super::super::grok_search::declaration);
    Ok((max, requires_grok))
}

/// A standalone Images request has no verified prior Responses owner. Start a new
/// chain even if the caller supplied session or turn headers for another model.
pub(in crate::personal_keys::gateway) async fn codex_image_request(
    account: &super::Account,
    client: &HeaderMap,
    caller_key: &str,
    request_id: &str,
    url: &reqwest::Url,
    mut body: Value,
) -> Result<(HeaderMap, axum::body::Bytes)> {
    let fields = body.as_object_mut().ok_or_else(upstream)?;
    let mut context = super::codex_adapter::Context::new(account, client, true);
    context.project(fields);
    super::codex_adapter::http_body(fields, false, false, false);
    account
        .upstream_settings
        .apply_body(fields)
        .map_err(invalid)?;
    let mut headers = request_headers(client, account, caller_key, false, false);
    context.headers(&mut headers, request_id);
    headers.remove(super::lite::HEADER);
    headers.insert(
        header::ACCEPT,
        header::HeaderValue::from_static("text/event-stream"),
    );
    let bytes = super::codex_adapter::encode(url, &mut headers, serde_json::to_vec(fields)?.into())
        .await
        .map_err(|_| upstream())?;
    Ok((headers, bytes))
}

pub(super) fn request_headers(
    client: &HeaderMap,
    account: &super::Account,
    caller_key: &str,
    native_compaction_v2: bool,
    compact: bool,
) -> HeaderMap {
    const FEATURES: &str = "x-codex-beta-features";
    let mut headers = if super::codex_adapter::uses_adapter(account) {
        super::codex_adapter::safe_client_headers(client, caller_key, account)
    } else {
        let mut headers = HeaderMap::new();
        for name in [
            "accept",
            "user-agent",
            "openai-beta",
            "x-client-request-id",
            FEATURES,
        ] {
            for value in client.get_all(name) {
                headers.append(name, value.clone());
            }
        }
        headers
    };
    // The configured client profile may inherit selected fields. Never read them
    // from raw inbound headers after filtering credentials and Connection options.
    if super::codex_adapter::is_codex(account) {
        let mut profile = HeaderMap::new();
        for name in ["originator", "version"] {
            if let Some(value) = headers.remove(name) {
                profile.insert(name, value);
            }
        }
        if let Some(ua) = headers.get(header::USER_AGENT) {
            profile.insert(header::USER_AGENT, ua.clone());
        }
        headers.extend(account.overrides.clone());
        account
            .upstream_settings
            .apply_headers(&mut headers, Some(&profile));
    } else {
        headers.extend(account.overrides.clone());
    }
    if compact {
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("application/json"),
        );
    } else if super::codex_adapter::uses_adapter(account) {
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("text/event-stream"),
        );
    }
    if native_compaction_v2 {
        let mut tokens: Vec<_> = headers
            .get_all(FEATURES)
            .iter()
            .flat_map(|value| value.as_bytes().split(|b| *b == b','))
            .map(<[u8]>::trim_ascii)
            .filter(|token| !token.is_empty())
            .collect();
        let feature = b"remote_compaction_v2".as_slice();
        if !tokens.contains(&feature) {
            tokens.push(feature);
            let value = header::HeaderValue::from_bytes(&tokens.join(&b','))
                .expect("tokens originate from valid header values");
            headers.insert(FEATURES, value);
        }
    }
    headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    headers.insert(header::ACCEPT_ENCODING, "identity".parse().unwrap());
    if let Some(token) = &account.token {
        headers.insert(header::AUTHORIZATION, token.clone());
    }
    headers
}

pub(in crate::personal_keys::gateway) fn response_headers(
    upstream: &HeaderMap,
    config: &crate::gemini_config::ResponseHeaders,
    account: &super::Account,
) -> HeaderMap {
    let mut headers = passthrough::response_headers(upstream, config);
    if super::codex_adapter::uses_adapter(account) {
        super::codex_adapter::filter_response(upstream, &mut headers);
    }
    passthrough::remove_private_headers(&mut headers, |s| account.echoes_credential(s));
    headers
}

fn standalone_error(
    gateway: &Gateway,
    account: &super::Account,
    response: &reqwest::Response,
    bytes: Vec<u8>,
    client_key: &str,
    error: Error,
    message: &str,
) -> dispatch::Reply {
    let status = response.status();
    let text = String::from_utf8_lossy(&bytes);
    if account.echoes_credential(&text) || text.contains(client_key) {
        return dispatch::Reply::Rejected(rejection::Rejection {
            error,
            switch: false,
            same_account: 0,
        });
    }
    let mut headers = response_headers(
        response.headers(),
        &gateway.store.8.response_headers,
        account,
    );
    headers
        .entry(header::CONTENT_TYPE)
        .or_insert("application/json".parse().unwrap());
    let trace = account.forwarded_request_id(response.headers(), client_key);
    let diagnostic = Error::new(status.as_u16(), "upstream_error", message)
        .with_upstream_status(status.as_u16());
    dispatch::Reply::UpstreamError((status, headers, bytes).into_response(), diagnostic, trace)
}

async fn finish_response(
    g: &Gateway,
    mut resp: reqwest::Response,
    account: &super::Account,
    claim: &Claim,
    call: &dispatch::Call,
    start: Instant,
    tools: &response_input::ToolNames,
) -> Result<dispatch::Reply> {
    let status = resp.status();
    let model = call.reply_model(claim);
    let grok_compact = call.compact.is_some() && account.platform == "grok";
    let upstream_id = account.upstream_request_id(resp.headers());
    let mut headers = response_headers(resp.headers(), &g.store.8.response_headers, account);
    let bytes = tokio::time::timeout(
        Duration::from_secs(120),
        response::read(&mut resp, g.store.8.response_read_limit()),
    )
    .await
    .map_err(|_| upstream())??;
    let media = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let is_sse =
        media.to_ascii_lowercase().contains("text/event-stream") || buffered::has_framing(&bytes);
    let mut observed = super::super::response_model::Observation::for_responses(claim);
    let mut terminal_usage = None;
    let mut saw_usage = false;
    let mut saw_generated_output = false;
    let (mut value, terminal_kind) = if is_sse {
        let text = std::str::from_utf8(&bytes).map_err(|_| upstream())?;
        let mut id = None;
        let mut identity = Ok(());
        let terminal = buffered::decode_with(text, account.platform == "grok", |event| {
            if call.inbound == Inbound::Messages {
                provider_messages::responses_reply::normalize_event(event);
            }
            if call.inbound == Inbound::Messages || account.platform == "grok" {
                saw_generated_output |=
                    paid::starts_ttft(false, event["type"].as_str().unwrap_or_default(), event);
            }
            if (account.platform != "openai" && call.inbound == Inbound::Responses
                || call.inbound == Inbound::Messages)
                && identity.is_ok()
            {
                identity = buffered::track_response_id(&mut id, event);
            }
            if call.inbound == Inbound::Chat {
                saw_usage |= [&event["usage"], &event["response"]["usage"]]
                    .into_iter()
                    .any(stream::has_usage);
                if matches!(
                    event["type"].as_str(),
                    Some(
                        "response.done"
                            | "response.completed"
                            | "response.incomplete"
                            | "response.failed"
                    )
                ) && terminal_usage.is_none()
                {
                    terminal_usage = event.get("usage").cloned();
                }
            }
            if account.platform == "grok" && call.inbound != Inbound::Chat {
                observed.searches.observe(event, true);
            }
            observed.openai(event, |s| account.echoes_credential(s))
        });
        identity?;
        match terminal {
            buffered::Terminal::Response { kind, value } => {
                headers.insert(
                    header::CONTENT_TYPE,
                    "application/json; charset=utf-8".parse().unwrap(),
                );
                (value, Some(kind))
            }
            buffered::Terminal::Failed {
                event,
                billable,
                receipt,
            } => {
                let terminal = receipt.as_ref().unwrap_or(&event);
                let billable = billable
                    || observed.has_images()
                    || (observed.searches.count() > 0 && !terminal["response"]["usage"].is_null());
                if (saw_generated_output || observed.searches.count() > 0) && !billable {
                    return Err(upstream());
                }
                if billable {
                    let r = &terminal["response"];
                    let measured = if call.inbound == Inbound::Chat {
                        let usage = r
                            .get("usage")
                            .filter(|v| !v.is_null())
                            .unwrap_or(&event["usage"]);
                        chat_bridge::meter(usage, true, false, claim, account, observed)?
                    } else {
                        verify_terminal(r, terminal["type"].as_str())?;
                        paid::responses_meter(r, claim, account, observed)?
                    };
                    paid::persist(
                        g,
                        claim,
                        measured,
                        account,
                        start,
                        None,
                        upstream_id.as_deref(),
                    )
                    .await?;
                }
                let mut failure =
                    stream::failure::Failure::parse(&event, account.platform == "grok")?;
                if let Some(tail) = receipt
                    .as_ref()
                    .filter(|tail| tail["type"] == "response.failed")
                {
                    let cause = stream::failure::Failure::parse(tail, true)?;
                    if cause.content_refusal {
                        failure = cause;
                    }
                }
                let rejection = failure.buffered(
                    account,
                    &call.key,
                    resp.headers(),
                    billable,
                    call.retry_after_cap,
                );
                return Ok(dispatch::Reply::Rejected(rejection));
            }
            buffered::Terminal::Missing => {
                if observed.has_images()
                    || grok_compact
                    || observed.searches.count() > 0
                    || call.inbound != Inbound::Responses
                    || tools.active()
                    || call.compact.as_ref().is_some_and(Compact::bridge)
                {
                    return Err(upstream());
                }
                // An incomplete wire response cannot settle the reservation.
                if media.is_empty() {
                    headers.insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
                }
                let rewritten = if account.model != model {
                    buffered::remap_lines(text, model)
                } else {
                    None
                };
                if rewritten.is_some() {
                    strip_digests(&mut headers);
                }
                return Ok(dispatch::Reply::Accepted(
                    (status, headers, rewritten.unwrap_or(bytes)).into_response(),
                ));
            }
        }
    } else {
        if call.inbound == Inbound::Messages {
            return Err(upstream());
        }
        let value = serde_json::from_slice(&bytes).map_err(|_| upstream())?;
        if account.platform == "grok" {
            observed
                .searches
                .observe_mapped(&value, false, |item| tools.search_item(item));
        }
        observed.openai(&value, |s| account.echoes_credential(s));
        (value, None)
    };
    if is_sse && account.platform == "grok" && call.inbound == Inbound::Chat {
        observed.searches.observe(&value, false);
    }
    let compact_object = call.compact.is_some()
        && !grok_compact
        && !is_sse
        && value["object"] == "response.compaction";
    let measured = if call.inbound == Inbound::Chat {
        if !matches!(value["status"].as_str(), Some("completed" | "incomplete")) {
            return Err(upstream());
        }
        if value["usage"].is_null()
            && let Some(usage) = terminal_usage
        {
            value["usage"] = usage;
        }
        let require_usage = grok::requires_usage(account, value["model"].as_str());
        if require_usage && value["usage"].is_null() {
            return Ok(dispatch::Reply::Rejected(grok::missing_usage()));
        }
        let meter = chat_bridge::meter(
            &value["usage"],
            saw_usage,
            value["status"] == "completed",
            claim,
            account,
            observed,
        )?;
        if require_usage && !meter.has_billable_tokens() {
            return Ok(dispatch::Reply::Rejected(grok::missing_usage()));
        }
        meter
    } else if compact_object {
        paid::meter_compact(
            &value,
            claim.max,
            &account.model,
            claim.uses_response_price(),
            observed,
        )?
    } else {
        if grok_compact && !is_sse && value.is_object() && value.get("status").is_none() {
            value["status"] = "completed".into();
        }
        if grok_compact && !is_sse && value.get("object").is_none() {
            if !terminal_status_matches(&value, None) {
                return Err(upstream());
            }
        } else {
            verify_terminal(&value, terminal_kind.as_deref())?;
        }
        paid::responses_meter(&value, claim, account, observed)?
    };
    if grok_compact && !measured.has_billable_tokens() {
        return Err(upstream());
    }
    paid::persist(
        g,
        claim,
        measured,
        account,
        start,
        None,
        upstream_id.as_deref(),
    )
    .await?;
    if call.inbound != Inbound::Responses {
        let reply = if call.inbound == Inbound::Messages {
            provider_messages::responses_reply::completion(&value, model)?
        } else {
            tools.restore_payload(&mut value);
            if super::codex_adapter::uses_adapter(account) {
                super::codex_adapter::chat_completion(&value, &claim.id, start, model)
                    .ok_or_else(upstream)?
            } else {
                chat_bridge::completion(&value, model)
            }
        };
        if let Some(turn) = &call.continuation {
            turn.accept(&value);
        }
        headers.remove(header::CONTENT_LENGTH);
        strip_digests(&mut headers);
        headers.remove(header::CONTENT_ENCODING);
        headers.insert(
            header::CONTENT_TYPE,
            "application/json; charset=utf-8".parse().unwrap(),
        );
        return Ok(dispatch::Reply::Accepted(
            (StatusCode::OK, headers, serde_json::to_vec(&reply)?).into_response(),
        ));
    }
    if grok_compact {
        if value["status"] != "completed" {
            return Err(upstream());
        }
        grok::compact::convert(&mut value)?;
    }
    let remap = value["model"]
        .as_str()
        .is_some_and(|reported| call.remap_response(claim, account, reported));
    if remap {
        value["model"] = json!(model);
    }
    let stamp = !grok_compact && !compact_object && value["created_at"].is_null();
    if stamp {
        value["created_at"] =
            json!(chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp());
    }
    if call.compact.as_ref().is_some_and(Compact::bridge) {
        strip_digests(&mut headers);
        headers.remove(header::CONTENT_LENGTH);
        headers.remove(header::CONTENT_ENCODING);
        return Ok(dispatch::Reply::Bridge {
            status,
            headers,
            value,
        });
    }
    let sanitized = crate::responses_sse::sanitize_failure(&mut value);
    let adapted = tools.restore_payload(&mut value);
    let bytes = if sanitized || is_sse || remap || stamp || adapted || grok_compact {
        headers.remove(header::CONTENT_LENGTH);
        headers.remove(header::CONTENT_ENCODING);
        strip_digests(&mut headers);
        serde_json::to_vec(&value)?
    } else {
        bytes
    };
    Ok(dispatch::Reply::Accepted(
        (status, headers, bytes).into_response(),
    ))
}

fn provider_error(code: u16) -> Error {
    match code {
        400 => invalid("Upstream rejected the request"),
        413 => Error::new(413, "invalid_request_error", "Request payload is too large"),
        529 => Error::new(
            503,
            "upstream_error",
            "Upstream service overloaded, please retry later",
        ),
        _ => messages::provider_error(code),
    }
}
fn strip_digests(h: &mut HeaderMap) {
    for name in [
        "etag",
        "content-md5",
        "digest",
        "content-digest",
        "repr-digest",
    ] {
        h.remove(name);
    }
}

fn verify_terminal(response: &Value, event: Option<&str>) -> Result<()> {
    if response["object"] == "response" && terminal_status_matches(response, event) {
        Ok(())
    } else {
        Err(upstream())
    }
}

fn terminal_status_matches(response: &Value, event: Option<&str>) -> bool {
    match response["status"].as_str() {
        Some("completed") => matches!(event, None | Some("response.completed" | "response.done")),
        Some("incomplete") => matches!(event, None | Some("response.incomplete")),
        Some("failed") => matches!(event, None | Some("response.failed")),
        Some("cancelled" | "canceled") => matches!(
            event,
            None | Some("response.cancelled" | "response.canceled")
        ),
        _ => false,
    }
}
