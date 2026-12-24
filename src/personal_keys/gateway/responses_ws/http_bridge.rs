//! One authorized Responses POST per downstream WebSocket turn.
use super::{Gateway, Result, http::encrypted, openai_ws::Account, wire::upstream};
use crate::personal_keys::gateway::messages::stream::framing::EventBuffer;
use axum::{
    body::Bytes,
    http::{HeaderMap, HeaderValue, header},
};
use serde_json::{Map, Value};
use tokio_tungstenite::tungstenite::Utf8Bytes;

/// Measure the ingress frame after account policy, before adding HTTP-only
/// framing or replaying history. Keep the original byte count on ordinary turns.
pub(super) fn first_payload_bytes(
    text: &str,
    original: &Map<String, Value>,
    fields: &Map<String, Value>,
    rewritten_tools: bool,
    strip_previous: bool,
    route: &super::Selection,
    tier: Option<Value>,
) -> Result<usize> {
    let model = fields["model"].as_str().ok_or_else(super::invalid)?;
    let mut reasoning = fields.get("reasoning").and_then(Value::as_object).cloned();
    let legacy = fields
        .get("reasoning_effort")
        .and_then(Value::as_str)
        .map(str::to_owned);
    super::paid::apply_effort(model, &mut reasoning, legacy.as_deref(), route);
    let changes = [
        (
            "previous_response_id",
            fields
                .get("previous_response_id")
                .filter(|_| !strip_previous)
                .cloned(),
        ),
        ("type", fields.get("type").cloned()),
        ("model", Some(Value::String(route.account.model.clone()))),
        (
            "reasoning",
            reasoning
                .map(Value::Object)
                .or_else(|| fields.get("reasoning").cloned()),
        ),
        (
            "reasoning_effort",
            legacy
                .map(Value::String)
                .or_else(|| fields.get("reasoning_effort").cloned()),
        ),
        ("service_tier", tier),
    ];
    if !rewritten_tools {
        let mut len = text.trim().len();
        let mut edits = changes
            .iter()
            .filter(|(key, value)| original.get(*key) != value.as_ref())
            .peekable();
        if edits.peek().is_none() {
            return Ok(len);
        }
        // Model and policy mutations preserve the rest of the incoming JSON.
        // Count the original escaped values and leave whitespace in the input alone.
        let raw: super::raw_fields::Fields<'_> = serde_json::from_str(text)?;
        for (key, value) in edits {
            let old = raw
                .0
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, v)| v.get());
            let new_bytes = value
                .as_ref()
                .map(serde_json::to_vec)
                .transpose()?
                .map_or(0, |v| v.len());
            len -= old.map_or(0, str::len);
            len += new_bytes;
            match (old, value) {
                // Inserted keys are ASCII. Include quotes, colon and comma.
                (None, Some(_)) => len += key.len() + 4,
                (Some(old), None) => {
                    // sjson deletes from the preceding comma, or from just
                    // inside the opening brace through the next comma.
                    let offset = old.as_ptr() as usize - text.as_ptr() as usize;
                    let sep = text[..offset]
                        .rfind([',', '{'])
                        .ok_or_else(super::invalid)?;
                    if text.as_bytes()[sep] == b'{' {
                        let tail = &text[offset + old.len()..];
                        let remaining = tail.trim_start();
                        len -= offset - sep - 1;
                        if remaining.starts_with(',') {
                            len -= tail.len() - remaining.len() + 1;
                        }
                    } else {
                        len -= offset - sep;
                    }
                }
                _ => (),
            }
        }
        return Ok(len);
    }
    // Tool normalization serializes the whole object. Borrow the conversation
    // and tool definitions, which may comprise most of a multi-MiB request.
    let mut outgoing: std::collections::BTreeMap<&str, &Value> =
        fields.iter().map(|(k, v)| (k.as_str(), v)).collect();
    for (key, value) in &changes {
        match value {
            Some(value) => {
                outgoing.insert(key, value);
            }
            None => {
                outgoing.remove(key);
            }
        }
    }
    Ok(serde_json::to_vec(&outgoing)?.len())
}

pub(super) struct Events {
    grok: bool,
    pub(super) ended: bool,
    response: reqwest::Response,
    input_digests: std::collections::HashSet<encrypted::Hash>,
    chunk: Bytes,
    frame: Option<EventBuffer>,
}

fn strip_none_effort(account: &Account, payload: &mut Map<String, Value>) {
    let official = account.destination.url.host_str().is_some_and(|host| {
        host.trim_end_matches('.')
            .eq_ignore_ascii_case("api.openai.com")
    });
    if (account.oauth.is_some() || official || account.passthrough)
        && !crate::accounts::model_names::astra(&account.model)
    {
        return;
    }
    let is_none = |value: &Value| {
        value
            .as_str()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("none"))
    };
    if payload.get("reasoning_effort").is_some_and(is_none) {
        payload.remove("reasoning_effort");
    }
    if let Some(reasoning) = payload.get_mut("reasoning").and_then(Value::as_object_mut) {
        if reasoning.get("effort").is_some_and(is_none) {
            reasoning.remove("effort");
        }
        if reasoning.is_empty() {
            payload.remove("reasoning");
        }
    }
}

// An explicit service rejection may be retried after empty lifecycle frames. Usage,
// tool items, or any other event makes provider execution ambiguous.
pub(super) fn unbilled_prelude(kind: &str, event: &Value) -> bool {
    (super::codex_adapter::is_replaceable_response_prelude(kind, event)
        || matches!(kind, "response.queued" | "error" | "response.failed"))
        && no_meter_or_output(event)
}

pub(in crate::personal_keys::gateway) fn no_meter_or_output(event: &Value) -> bool {
    let empty = |field: &Value| field.is_null() || field.as_array().is_some_and(Vec::is_empty);
    super::wire::zero_usage(&event["usage"])
        && super::wire::zero_usage(&event["response"]["usage"])
        && super::wire::zero_usage(&event["tool_usage"])
        && super::wire::zero_usage(&event["response"]["tool_usage"])
        && empty(&event["response"]["output"])
        && empty(&event["output"])
        && event["data"].is_null()
}

pub(super) enum Start {
    Streaming(Events),
    Rejected {
        error: super::Error,
        service_unavailable: bool,
    },
}

async fn send(
    g: &Gateway,
    account: &Account,
    mut payload: Map<String, Value>,
    turn_state: Option<&HeaderValue>,
    request_headers: HeaderMap,
) -> Result<reqwest::Response> {
    for field in ["type", "generate", "previous_response_id"] {
        payload.remove(field);
    }
    if account.platform == "openai" {
        strip_none_effort(account, &mut payload);
    }
    payload.insert("stream".into(), true.into());
    let destination = &account.destination;
    let url = &destination.url;
    let addresses = destination.addresses().await.map_err(|_| upstream())?;
    let mut headers = if account.platform == "grok" {
        let mut headers = super::http::grok::headers(&request_headers, account, None);
        if let Some(id) = payload.get("prompt_cache_key").and_then(Value::as_str) {
            headers.insert(
                "x-grok-conv-id",
                HeaderValue::from_str(id).map_err(|_| upstream())?,
            );
        }
        headers
    } else if super::codex_adapter::is_codex(account) {
        let mut headers = request_headers;
        if let Some(state) = turn_state {
            headers.insert(super::turn_state::HEADER, state.clone());
        }
        headers
    } else {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            account.token.clone().ok_or_else(upstream)?,
        );
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("text/event-stream"),
        );
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        if let Some(state) = turn_state {
            headers.insert(super::turn_state::HEADER, state.clone());
        }
        headers.extend(account.overrides.clone());
        headers
    };
    let body = Bytes::from(serde_json::to_vec(&payload)?);
    let body = if super::codex_adapter::is_codex(account) {
        super::codex_adapter::encode(url, &mut headers, body)
            .await
            .map_err(|_| upstream())?
    } else {
        body
    };
    let response = if let (Some(proxy), Some(ip)) = (&account.proxy, addresses.first()) {
        proxy
            .pinned_post(url, *ip, headers, body)
            .await
            .ok_or_else(upstream)?
    } else {
        let transport =
            g.openai.dispatch
                .account_client(&account.id, account.proxy.as_ref(), url, addresses, None)?;
        let request = transport
            .client
            .post(url.clone())
            .headers(headers)
            .body(body);
        transport
            .send(&g.store, request)
            .await
            .map_err(|_| upstream())?
    };
    Ok(response)
}

impl Events {
    pub(super) async fn start(
        g: &Gateway,
        account: &Account,
        payload: Map<String, Value>,
        turn_state: Option<&HeaderValue>,
        request_headers: HeaderMap,
        caller_key: &str,
        session: Option<&encrypted::Session>,
    ) -> Result<Start> {
        // Once response headers prove a rejection, its bookkeeping must finish
        // even when the response arrived at the end of the network deadline.
        let timeout = std::time::Duration::from_secs(g.store.8.openai_ws.read_timeout_seconds);
        let input_digests = payload
            .get("input")
            .map(encrypted::History::digests)
            .unwrap_or_default();
        let mut response = tokio::time::timeout(
            timeout,
            send(g, account, payload, turn_state, request_headers),
        )
        .await
        .map_err(|_| upstream())??;
        let status = response.status();
        if !status.is_success() {
            if !status.is_client_error() && !status.is_server_error() {
                return Err(upstream());
            }
            let (bytes, complete) = super::super::error_events::Provider::read_body(
                &mut response,
                super::wire::LIMIT,
                std::time::Duration::from_secs(2),
            )
            .await;
            let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            if status.as_u16() == 400
                && complete
                && crate::accounts::openai_health::error_code(&value).as_deref()
                    == Some("invalid_encrypted_content")
            {
                g.openai.ws.history.remember(
                    session.ok_or_else(upstream)?,
                    input_digests,
                    g.store.gateway_session_ttl(),
                );
            }
            let error =
                super::Error::new(status.as_u16(), "upstream_error", "Upstream request failed")
                    .with_upstream_status(status.as_u16());
            // A partial error body or an attached meter can conceal work already
            // performed. Preserve its reservation for reconciliation.
            if !no_meter_or_output(&value) || status.is_server_error() && !complete {
                return Err(error);
            }
            if account.platform == "grok" {
                if !complete {
                    return Err(error);
                }
                let rejection = crate::accounts::grok_quota::rejection::observe(
                    &g.store,
                    account,
                    response.headers(),
                    status.as_u16(),
                    &bytes,
                    caller_key,
                    std::time::SystemTime::now().into(),
                )
                .await;
                return Ok(Start::Rejected {
                    error,
                    service_unavailable: rejection.class.switch(status.as_u16()),
                });
            }
            let signal = super::signals::Signals::new(&bytes, &value);
            let mut error = error;
            error.6 = super::super::recovery::read(
                status.as_u16(),
                &value,
                signal.capacity,
                response.headers(),
            );
            if signal.should_observe(account, status.as_u16())
                && let Err(error) = signal
                    .observe(g, account, status.as_u16(), response.headers())
                    .await
            {
                return Ok(Start::Rejected {
                    error,
                    service_unavailable: false,
                });
            }
            let ineligible = error.6.reason == super::super::recovery::Reason::Ineligible;
            return Ok(Start::Rejected {
                error,
                service_unavailable: complete
                    && !signal.context
                    && (matches!(status.as_u16(), 429 | 500 | 502..=504 | 529)
                        || ineligible
                        || status.as_u16() == 400 && (signal.capacity || signal.processing)),
            });
        }
        if account.platform == "grok"
            && crate::accounts::grok_quota::passive::observe(
                &g.store,
                account,
                response.headers(),
                status.as_u16(),
                caller_key,
            )
            .await
            .is_err()
        {
            g.store
                .log_warning("gateway.grok", "Grok quota observation could not be saved");
        }
        Ok(Start::Streaming(Self::from_response(
            response,
            input_digests,
            account.platform == "grok",
            g.store.8.sse_limits,
        )))
    }

    fn from_response(
        response: reqwest::Response,
        input_digests: std::collections::HashSet<encrypted::Hash>,
        grok: bool,
        limits: crate::gemini_config::SseLimits,
    ) -> Self {
        Self {
            grok,
            ended: false,
            response,
            input_digests,
            chunk: Bytes::new(),
            frame: Some(EventBuffer::new(limits)),
        }
    }

    pub(super) fn mark_rejected_input(&mut self, g: &Gateway, session: &encrypted::Session) {
        g.openai.ws.history.remember(
            session,
            std::mem::take(&mut self.input_digests),
            g.store.gateway_session_ttl(),
        );
    }

    pub(super) fn headers(&self) -> &HeaderMap {
        self.response.headers()
    }

    pub(super) fn turn_state(&self) -> Option<&HeaderValue> {
        self.response.headers().get(super::turn_state::HEADER)
    }

    pub(super) async fn next(&mut self) -> Result<Utf8Bytes> {
        loop {
            let buffer = self.frame.as_mut().ok_or_else(upstream)?;
            let event = if !self.chunk.is_empty() {
                let n = self
                    .chunk
                    .iter()
                    .position(|b| *b == b'\n')
                    .map_or(self.chunk.len(), |i| i + 1);
                buffer
                    .push(&self.chunk.split_to(n))
                    .map_err(|_| upstream())?
            } else if let Some(bytes) = self.response.chunk().await.map_err(|_| upstream())? {
                self.chunk = bytes;
                continue;
            } else {
                let tail = self
                    .frame
                    .take()
                    .expect("open stream")
                    .finish()
                    .map_err(|_| upstream())?;
                self.ended = true;
                Some(tail)
            };
            if let Some(raw) = event {
                let text = std::str::from_utf8(&raw).map_err(|_| upstream())?;
                if self.grok && super::http::grok::billing_ping(text) {
                    continue;
                }
                let data = text
                    .lines()
                    .filter_map(|line| line.strip_prefix("data:"))
                    .map(|line| line.strip_prefix(' ').unwrap_or(line))
                    .collect::<Vec<_>>()
                    .join("\n");
                // Only a Responses terminal event can finish and settle the turn.
                if self.grok && data.trim() == "[DONE]" {
                    self.ended = true;
                    return Err(upstream());
                }
                if !data.trim().is_empty() && data.trim() != "[DONE]" {
                    if text.lines().any(|line| line.starts_with("event:")) {
                        let mut event: Value =
                            serde_json::from_str(&data).map_err(|_| upstream())?;
                        if crate::responses_sse::normalize_frame(text, &mut event) {
                            return Ok(event.to_string().into());
                        }
                    }
                    return Ok(data.into());
                }
            }
        }
    }
}

#[cfg(test)]
mod codex_transport_tests;
