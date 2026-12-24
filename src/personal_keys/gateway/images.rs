//! Images gateway for native API-key upstreams.
mod backfill;
mod bridge;
mod codex;
mod concurrency;
mod dispatch;
mod keepalive;
mod upstream;
pub(super) mod video;
use super::error_events::{Attempt, Endpoint as LogEndpoint, Provider};
pub(super) use concurrency::Limiter;
use dispatch::{Call, Reply};
mod price;
use super::ranked_groups as ranked;
mod repo;
mod stream;
pub(super) mod tasks;
use super::{Error, Gateway, Result, eligibility, messages, slots, usage};
use crate::{
    accounts::openai_ws::Account,
    image_request::{
        Endpoint, ImageRequest,
        output::{ImageOutput, Tier},
    },
};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::header,
    response::{IntoResponse, Response},
};
use bigdecimal::BigDecimal;
pub(super) use price::{GeminiImagePrice, ImagePricing, Quote, ResponsesImagePrice, Schedule};
use serde_json::Value;
use std::time::{Duration, Instant};

const NO_ACCOUNTS: &str = "No available compatible accounts";
impl Error {
    fn no_image_accounts(&self) -> bool {
        self.2 == NO_ACCOUNTS || self.1 == "grok_media_no_eligible_account"
    }
}
pub(super) fn capacity(doc: &Value) -> bool {
    [&doc["error"], &doc["response"]["error"], doc]
        .into_iter()
        .any(|err| {
            let field = |name: &str| err[name].as_str().unwrap_or("").trim().to_ascii_lowercase();
            let code = field("code");
            let kind = field("type");
            let message = field("message");
            [&code, &kind, &message].into_iter().any(|text| {
                super::responses_ws::capacity_message(text)
                    || ["server_is_overloaded", "server_overloaded", "slow_down"]
                        .iter()
                        .any(|signal| text.contains(signal))
            }) || (kind == "server_error" || code == "server_error")
                && (message.contains("upstream service overloaded")
                    || message.contains("upstream service is temporarily overloaded"))
        })
}

fn grok_unavailable() -> Error {
    Error::new(
        503,
        "grok_media_no_eligible_account",
        "No eligible Grok media accounts",
    )
}
fn unavailable() -> Error {
    Error::new(503, "api_error", NO_ACCOUNTS)
}
fn invalid(message: &str) -> Error {
    Error::new(400, "invalid_request_error", message)
}
fn platform_error() -> Error {
    Error::new(
        404,
        "not_found_error",
        "Images API is not supported for this platform",
    )
}
fn upstream_error() -> Error {
    Error::new(502, "upstream_error", "Upstream image request failed")
}

pub(super) fn base_text(value: &BigDecimal, sub: bool) -> Result<String> {
    if sub {
        let units = super::tariff::account_stats::units_e10(value).ok_or_else(Error::storage)?;
        Ok(crate::groups::point_number(units, 10).to_string())
    } else {
        Ok(super::tariff::group::amount(value.clone())?.text())
    }
}

pub(super) async fn ingress(State(mut g): State<Gateway>, req: Request) -> Response {
    g.store.pin_gateway_policy();
    let mut attempt = None;
    match process(&g, req, &mut attempt).await {
        Ok(r) => r,
        Err(e) => {
            if let Some(observer) = attempt {
                observer.failed(&g.store, &e).await;
            }
            super::responses_ws::http::reply(e)
        }
    }
}

pub(super) async fn read_body(g: &Gateway, body: axum::body::Body) -> Result<axum::body::Bytes> {
    let limit = g.store.8.max_body_size.unwrap_or(256 << 20);
    tokio::time::timeout(Duration::from_secs(30), to_bytes(body, limit))
        .await
        .map_err(|_| Error::new(408, "invalid_request_error", "Request body read timeout"))?
        .map_err(|e| {
            if std::error::Error::source(&e)
                .is_some_and(|c| c.is::<http_body_util::LengthLimitError>())
            {
                Error::new(413, "invalid_request_error", "Request body too large")
            } else {
                invalid("Failed to read request body")
            }
        })
}

async fn process(g: &Gateway, req: Request, attempt: &mut Option<Attempt>) -> Result<Response> {
    let handler_start = Instant::now();
    let (parts, body) = req.into_parts();
    let endpoint = if parts.uri.path().ends_with("/edits") {
        Endpoint::Edits
    } else {
        Endpoint::Generations
    };
    let operation = crate::image_request::video::Operation::from_path(parts.uri.path());
    let path = operation.map_or(endpoint.path(), |v| v.path());
    let (key, peer, auth) = g
        .authenticate(
            &parts,
            !g.store.8.simple_mode,
            Some((attempt, LogEndpoint::Media(path))),
        )
        .await?;
    let principal = super::ingress::ModerationPrincipal::from(&auth.row);
    let cap = auth.row.owner_concurrency;
    let allows_images = auth.row.allows_images;
    if !matches!(auth.row.group_platform.as_deref(), Some("openai")) {
        return Err(if operation.is_some() {
            video::unsupported()
        } else {
            platform_error()
        });
    }
    let group_platform = auth.row.group_platform.clone();
    if operation.is_some() && group_platform.as_deref() == Some("openai") {
        return Err(video::unsupported());
    }
    if let Some(expected) = parts.extensions.get::<tasks::SubmittedPlatform>()
        && group_platform.as_ref() != Some(&expected.0)
    {
        return Err(platform_error());
    }
    auth.finish(g).await?;
    let permit = g.openai
        .dispatch
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| unavailable())?;
    let bytes = read_body(g, body).await?;
    let purpose = path.as_bytes();
    let digest = crate::personal_keys::crypto::digest(&g.store.1, purpose, &bytes);
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let session = if operation.is_none() && group_platform.as_deref() != Some("grok") {
        match super::openai_session::explicit_header(&parts.headers) {
            Some(seed) => super::openai_session::Session::from_seed(g, seed),
            None if !content_type.to_ascii_lowercase().starts_with("multipart/") => {
                std::str::from_utf8(&bytes).ok().and_then(|body| {
                    super::openai_session::Session::from_seed(
                        g,
                        gjson::get(body, "prompt_cache_key").str(),
                    )
                })
            }
            None => None,
        }
    } else {
        None
    };
    let request = if let Some(operation) = operation {
        let request = ImageRequest::read_video(operation, content_type, bytes)
            .await
            .map_err(|m| invalid(&m))?;
        Ok(request)
    } else {
        ImageRequest::read(endpoint, content_type, bytes).await
    }
    .map_err(|m| invalid(&m))?;
    if let Some(observer) = attempt.as_mut() {
        observer.identify(&request.model, request.stream);
    }
    if !allows_images {
        return Err(super::responses_ws::image_intent::denied());
    }
    principal
        .check(
            g,
            path,
            &request.model,
            crate::settings::risk_control::Body::Images(&request),
        )
        .await?;
    crate::settings::ops::system_logs::access::timings::begin_routing(handler_start);
    let image_slot = g.image_limiter.acquire().await?;
    let identity = messages::request_identity(&parts.headers)?;
    let user_slot = slots::user(g, &principal.owner, &principal.key, cap).await?;
    let keepalive = keepalive::period(
        g.store.8.stream_timing.image_nonstream_keepalive_interval,
        &request,
        &parts.headers,
        parts.extensions.get::<tasks::SubmittedPlatform>().is_some(),
    );
    let (admitted, heartbeat) = keepalive
        .map(|period| {
            let (tx, rx) = tokio::sync::oneshot::channel();
            (tx, (period, rx))
        })
        .unzip();
    let call = Call {
        principal,
        key: zeroize::Zeroizing::new(key.to_owned()),
        peer,
        identity: identity.map(str::to_owned),
        request,
        session,
        headers: parts.headers,
        digest,
    };
    let mut observer = attempt.take().ok_or_else(Error::storage)?;
    let (watcher, waiting) = tokio::sync::watch::channel(());
    let g = g.clone();
    let context = crate::settings::ops::system_logs::access::Context::current();
    let worker = tokio::spawn(context.run(async move {
        let result = call
            .run(
                &g,
                watcher,
                (permit, image_slot, user_slot),
                &mut observer,
                admitted,
            )
            .await;
        if let Err(e) = &result {
            observer.failed(&g.store, e).await;
        }
        result
    }));
    keepalive::respond(heartbeat, async move {
        let result = worker.await;
        drop(waiting);
        result.map_err(|_| Error::storage())?
    })
    .await
}

async fn forward(
    g: &Gateway,
    account: Account,
    receipt: dispatch::Admission,
    call: &Call,
    watcher: &tokio::sync::watch::Sender<()>,
    observer: &Attempt,
    slots: impl Send + 'static,
) -> Result<Reply> {
    let request = &call.request;
    let requested = request.count;
    let size = request.size.clone();
    let add_base64 = account.platform == "openai"
        && account.images_url_to_base64
        && request.response_format != "url";
    let drain = match g.store.8.stream_timing.image_stream_data_interval_timeout {
        0 => 900,
        seconds => seconds,
    };
    let oauth = account.oauth.is_some() && account.platform == "openai";
    let mut requested_format = String::new();
    let mut bridge = oauth && !crate::image_request::codex::direct(&account.model);
    let start = Instant::now();
    let header_timeout = g.store.8.stream_timing.response_header_timeout;
    // A connected client can wait for the whole body. Start one drain timer
    // on disconnect and retain its deadline across headers and body reads.
    let disconnected = std::sync::OnceLock::new();
    let expired = async {
        watcher.closed().await;
        disconnected.set(tokio::time::Instant::now()).ok();
        tokio::time::sleep(Duration::from_secs(drain)).await;
    };
    tokio::pin!(expired);
    let mut response = loop {
        if bridge {
            crate::settings::ops::system_logs::access::selected(
                &account.id,
                account.platform,
                &request.model,
                &account.model,
                crate::image_request::codex::RESPONSES,
            );
        }
        let (client, req) = match upstream::prepare(
            g,
            &account,
            call,
            observer,
            bridge,
            &receipt,
            &mut requested_format,
        )
        .await
        {
            Ok(prepared) => prepared,
            Err(e) => {
                receipt.discard(g).await?;
                return Err(e);
            }
        };
        let send = client.execute(&g.store, req);
        let receive_headers = async {
            if header_timeout == 0 {
                send.await
            } else {
                tokio::time::timeout(Duration::from_secs(header_timeout), send)
                    .await
                    .map_err(|_| upstream_error())?
            }
            .map_err(|_| upstream_error())
        };
        let received = tokio::select! {
            result = receive_headers => result,
            () = &mut expired => Err(upstream_error()),
        };
        crate::settings::ops::system_logs::access::timings::upstream_finished(start);
        if received.is_ok() {
            account.started(&g.openai.ws.transient);
        }
        let response = received.inspect_err(|_| observer.transport_failure(&account))?;
        if !bridge
            && oauth
            && crate::image_request::codex::fallback_allowed(
                &account.model,
                response.status().as_u16(),
            )
        {
            if watcher.is_closed() {
                receipt.discard(g).await?;
                return Err(Error::new(499, "api_error", "Client disconnected"));
            }
            bridge = true;
            continue;
        }
        break response;
    };
    let status = response.status();
    let trace = account.forwarded_request_id(response.headers(), &call.key);
    if status.is_client_error() || status.is_server_error() {
        let limit = (512 << 10).max(g.store.8.upstream_diagnostic_bytes());
        let (raw, complete) = tokio::select! {
            body=Provider::read_body(&mut response,limit,Duration::from_secs(30))=>body,
            ()=&mut expired=>(Vec::new(),false),
        };
        if !complete
            || serde_json::from_slice::<Value>(&raw)
                .is_ok_and(|v| !super::responses_ws::http_bridge::no_meter_or_output(&v))
        {
            return Err(upstream_error());
        }
        let decision = if oauth
            && let Some(failure) = bridge::Failure::capability_http(status.as_u16(), &raw)
        {
            Ok(failure
                .rejection(g, &account, &call.key, response.headers(), true, true)
                .await)
        } else {
            super::responses_ws::http::rejection::image(
                g, &response, &raw, complete, &account, &call.key,
            )
            .await
        };
        let rejection = match decision {
            Ok(r) => r,
            Err(e) => {
                receipt.discard(g).await?;
                return Err(e);
            }
        };
        observer.observe_rejection(
            &rejection.error,
            &account.id,
            account.platform,
            account.proxy.as_ref(),
            account.passthrough,
            trace.as_deref(),
        );
        return Ok(Reply::Rejected(rejection));
    }
    if !status.is_success() {
        receipt.discard(g).await?;
        return Err(upstream_error().with_upstream_status(status.as_u16()));
    }
    if request.grok
        && crate::accounts::grok_quota::passive::observe(
            &g.store,
            &account,
            response.headers(),
            status.as_u16(),
            &call.key,
        )
        .await
        .is_err()
    {
        g.store
            .log_warning("gateway.grok", "Grok quota observation could not be saved");
    }
    let mut headers = super::responses_ws::http::response_headers(
        response.headers(),
        &g.store.8.response_headers,
        &account,
    );
    let receipt = match receipt {
        dispatch::Admission::Image(r) => r,
        dispatch::Admission::Video(draft) => {
            let raw = tokio::select! {
                result=super::count::response::read_bounded(&mut response,g.store.8.response_read_limit())=>result.map_err(|e|e.gateway())?,
                ()=&mut expired=>return Err(upstream_error()),
            };
            draft.accept(g, &account, &call.key, &raw).await?;
            headers
                .entry(header::CONTENT_TYPE)
                .or_insert(header::HeaderValue::from_static("application/json"));
            headers.insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("no-store"),
            );
            return Ok(Reply::Complete((status, headers, raw).into_response()));
        }
    };
    if request.stream
        && (oauth
            || response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.to_ascii_lowercase().contains("text/event-stream")))
    {
        headers
            .entry(header::CONTENT_TYPE)
            .or_insert(header::HeaderValue::from_static("text/event-stream"));
        headers.insert(
            "x-client-request-id",
            receipt.id.parse().map_err(|_| Error::storage())?,
        );
        headers.remove(header::CONTENT_LENGTH);
        if oauth {
            headers.insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("text/event-stream"),
            );
            headers.remove(header::CONTENT_ENCODING);
            headers.remove(header::ETAG);
        }
        let task = stream::Task {
            key: oauth.then(|| call.key.clone()),
            bridge: bridge.then(|| {
                bridge::Stream::new(request, &account.model, g.store.8.response_read_limit())
            }),
            direct: (oauth && !bridge).then(|| stream::Direct {
                model: request.model.clone(),
                endpoint: request.endpoint,
                format: requested_format,
                url: request.response_format == "url",
            }),
            receipt,
            gateway: g.clone(),
            observer: observer.clone(),
            account,
            start,
            size,
            trace: repo::SourceReceipt {
                trace,
                endpoint: if bridge {
                    Some(crate::image_request::codex::RESPONSES)
                } else {
                    oauth.then(|| request.endpoint.codex_path())
                },
            },
            disconnected: disconnected.get().copied(),
        };
        return task.start(response, headers, slots, watcher.clone()).await;
    }
    let headers_upstream = response.headers().clone();
    let reject = async |failure: bridge::Failure| {
        let rejection = failure
            .rejection(g, &account, &call.key, &headers_upstream, true, true)
            .await;
        observer.observe_rejection(
            &rejection.error,
            &account.id,
            account.platform,
            account.proxy.as_ref(),
            account.passthrough,
            trace.as_deref(),
        );
        Ok(Reply::Rejected(rejection))
    };
    use super::count::response::read_bounded;
    let raw = tokio::select! {
        result=read_bounded(&mut response,g.store.8.response_read_limit())=>match result {
            Ok(body)=>body,
            Err(failure)=>return Err(failure.gateway()),
        },
        ()=&mut expired=>return Err(upstream_error()),
    };
    let (reply, output, usage) = if request.grok {
        let reply: Value = serde_json::from_slice(&raw).unwrap_or_default();
        let output = ImageOutput::from_json(&reply, 0, &size);
        if output.count == 0 {
            let error = Error::new(
                502,
                "upstream_error",
                "xAI upstream returned no image output",
            )
            .with_upstream_status(502);
            observer.observe_rejection(
                &error,
                &account.id,
                account.platform,
                account.proxy.as_ref(),
                account.passthrough,
                trace.as_deref(),
            );
            return Ok(Reply::Rejected(
                super::responses_ws::http::rejection::Rejection {
                    error,
                    switch: true,
                    same_account: 0,
                },
            ));
        }
        let usage = super::responses_ws::image_usage(&reply).ok_or_else(upstream_error)?;
        (reply, output, usage)
    } else if bridge {
        match bridge::synchronous(&raw, request, &account.model)? {
            Ok(result) => result,
            Err(failure) => return reject(failure).await,
        }
    } else {
        let parsed = serde_json::from_slice::<Value>(&raw);
        let mut reply = match parsed {
            Ok(doc) => doc,
            Err(_) if oauth => {
                return reject(bridge::Failure::bad_response(
                    "invalid Images API JSON response",
                ))
                .await;
            }
            Err(_) => return Err(upstream_error()),
        };
        if oauth && let Some(failure) = bridge::Failure::native_error(&reply) {
            return reject(failure).await;
        }
        if !oauth && (!reply.is_object() || !reply["error"].is_null()) {
            return Err(upstream_error());
        }
        let mut usage = super::responses_ws::image_usage(&reply).ok_or_else(upstream_error)?;
        let output = if oauth {
            if reply["usage"].is_object()
                && reply["usage"]["output_tokens_details"]
                    .get("image_tokens")
                    .is_none()
            {
                usage.2 = usage.0.output.try_into().map_err(|_| upstream_error())?;
            }
            match codex::normalize(&mut reply, request, &requested_format) {
                Ok(out) => out,
                Err(_) => {
                    return reject(bridge::Failure::bad_response(
                        "Images API returned no image output",
                    ))
                    .await;
                }
            }
        } else {
            ImageOutput::from_json(&reply, requested, &size)
        };
        (reply, output, usage)
    };
    if account.platform == "openai" {
        g.openai.ws.transient
            .report(&g.store, &account.id, true, None)
            .await;
    }
    receipt
        .measure(
            g,
            output,
            usage,
            None,
            start.elapsed().as_millis() as i64,
            repo::SourceReceipt {
                trace,
                endpoint: if bridge {
                    Some(crate::image_request::codex::RESPONSES)
                } else {
                    oauth.then(|| request.endpoint.codex_path())
                },
            },
        )
        .await?;
    let json_type = header::HeaderValue::from_static("application/json");
    if bridge {
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json; charset=utf-8"),
        );
    } else if g.store.8.response_headers.enabled() {
        headers.insert(header::CONTENT_TYPE, json_type);
    } else {
        headers.entry(header::CONTENT_TYPE).or_insert(json_type);
    }
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        "x-client-request-id",
        receipt.id.parse().map_err(|_| Error::storage())?,
    );
    let body = if oauth {
        headers.remove(header::CONTENT_LENGTH);
        headers.remove(header::CONTENT_ENCODING);
        headers.remove(header::ETAG);
        axum::body::Body::from(serde_json::to_vec(&reply)?)
    } else if add_base64 && backfill::needed(&reply) {
        for key in [
            header::CONTENT_LENGTH,
            header::CONTENT_ENCODING,
            header::ETAG,
        ] {
            headers.remove(key);
        }
        backfill::body(g.clone(), account, reply, slots)?
    } else {
        axum::body::Body::from(raw)
    };
    Ok(Reply::Complete((status, headers, body).into_response()))
}
