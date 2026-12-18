//! OpenAI API key accounts using the native Chat Completions wire protocol.
mod anthropic;
mod messages_reply;
mod reasoning;
pub(super) use messages_reply::{arguments, call_id, emit, end, tool_input};
mod responses;
use super::super::{Account, text_usage};
use super::*;
use crate::personal_keys::gateway::stream_read::Failure as StreamFailure;
use crate::personal_keys::gateway::{
    TextTokens,
    messages::stream::{Output, framing::EventBuffer},
    response_model::Observation,
};
use dispatch::Reply;

pub(super) fn images(src: &Map<String, Value>) -> bool {
    src.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
        .any(|part| {
            matches!(
                part["type"].as_str().map(str::trim),
                Some("image_url" | "input_image")
            )
        })
}

pub(super) fn validate(body: &Map<String, Value>, grok: bool) -> Result<Option<u64>> {
    let messages = body
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("messages must be an array"))?;
    let supported_messages = messages.iter().all(|m| {
        m.is_object()
            && m["audio"].is_null()
            && match &m["content"] {
                Value::Null | Value::String(_) => true,
                Value::Array(parts) => parts.iter().all(|p| {
                    matches!(p["type"].as_str(), Some("text" | "refusal"))
                        || m["role"] == "user"
                            && p["type"] == "image_url"
                            && p["image_url"]["url"]
                                .as_str()
                                .is_some_and(|s| !s.trim().is_empty())
                        || grok
                            && matches!(
                                p["type"].as_str(),
                                Some("image_url" | "input_image" | "input_text")
                            )
                        || m["role"] == "assistant"
                            && matches!(p["type"].as_str(), Some("thinking" | "reasoning"))
                }),
                _ => false,
            }
    });
    if !supported_messages
        || body
            .get("modalities")
            .is_some_and(|v| !v.as_array().is_some_and(|a| a.iter().all(|m| m == "text")))
        || body.contains_key("audio")
        || !grok && body.contains_key("web_search_options")
        || body.get("n").is_some_and(|v| v.as_u64() != Some(1))
        || body.get("tools").is_some_and(|v| {
            !(grok && v.is_null())
                && !v.as_array().is_some_and(|tools| {
                    tools.iter().all(|t| {
                        matches!(t["type"].as_str(), Some("function" | "custom"))
                            || grok && super::super::super::grok_search::declaration(t)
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
    body.get("max_completion_tokens")
        .or_else(|| body.get("max_tokens"))
        .map(|v| {
            v.as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| invalid("Invalid completion token limit"))
        })
        .transpose()
}

pub(super) fn stream_options(original: Option<&Value>) -> Result<Value> {
    let mut options = match original {
        None | Some(Value::Null) => Map::new(),
        Some(v) => v
            .as_object()
            .ok_or_else(|| invalid("Invalid stream_options"))?
            .clone(),
    };
    options.insert("include_usage".into(), true.into());
    Ok(Value::Object(options))
}
pub(super) fn messages(original: &Value, account: &Account, raw: bool) -> Option<Value> {
    let host = account.destination.url.host_str();
    let deepseek = account.platform == "deepseek" || host == Some("api.deepseek.com");
    let opencode = account.platform == "opencode_go" || opencode_session::official(account);
    let strict_role = matches!(account.platform, "kimi" | "zhipu")
        || deepseek
        || opencode && account.model.starts_with("deepseek")
        || matches!(
            host,
            Some(
                "api.kimi.com"
                    | "api.moonshot.cn"
                    | "api.moonshot.ai"
                    | "open.bigmodel.cn"
                    | "api.z.ai"
            )
        );
    let missing_reasoning = |m: &Value| {
        deepseek
            && m["role"].as_str().is_some_and(|s| s.trim() == "assistant")
            && (m["reasoning_content"].is_null() || m["reasoning_content"] == "")
    };
    let alias = raw && account.chat_reasoning;
    let messages = original.as_array()?;
    if !messages.iter().any(|m| {
        strict_role && m["role"] == "developer"
            || missing_reasoning(m)
            || alias && reasoning::request(m).is_some()
    }) {
        return None;
    }
    let mut messages = messages.clone();
    for m in &mut messages {
        if strict_role && m["role"] == "developer" {
            m["role"] = "system".into();
        }
        if alias && let Some(value) = reasoning::request(m) {
            m["reasoning"] = Value::String(value.into());
        }
        if missing_reasoning(m) {
            m["reasoning_content"] = " ".into();
        }
    }
    Some(Value::Array(messages))
}
pub(super) fn headers(client: &HeaderMap, account: &Account, streaming: bool) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    h.insert(
        header::ACCEPT,
        if streaming {
            "text/event-stream"
        } else {
            "application/json"
        }
        .parse()
        .unwrap(),
    );
    for name in ["accept-language", "user-agent"] {
        for value in client.get_all(name) {
            h.append(name, value.clone());
        }
    }
    if let Some(token) = &account.token {
        h.insert(header::AUTHORIZATION, token.clone());
    }
    h.extend(account.overrides.clone());
    h
}

pub(super) struct Receipt<'a> {
    gateway: &'a Gateway,
    claim: &'a Claim,
    account: &'a Account,
    start: Instant,
    request_id: Option<String>,
    observed: Observation,
    tokens: Option<TextTokens>,
    pub(super) auxiliary: TextTokens,
    first_token: Option<i64>,
}
impl<'a> Receipt<'a> {
    pub(super) fn new(
        gateway: &'a Gateway,
        claim: &'a Claim,
        account: &'a Account,
        start: Instant,
        request_id: Option<String>,
    ) -> Self {
        Self {
            gateway,
            claim,
            account,
            start,
            request_id,
            observed: Default::default(),
            tokens: None,
            auxiliary: Default::default(),
            first_token: None,
        }
    }
    fn observe(&mut self, v: &Value) -> Result<()> {
        self.observed
            .openai(v, |s| self.account.echoes_credential(s));
        if !v["usage"].is_null() {
            let limits = model_limits(self.account)?;
            let tokens = text_usage::parse_chat(
                &v["usage"],
                limits,
                self.claim.max,
                self.account.platform,
                self.claim.image_input,
            );
            self.tokens = Some(tokens.ok_or_else(upstream)?);
        }
        Ok(())
    }
    fn can_retry(&self, out: &Output<'_>) -> bool {
        out.connected()
            && !out.started()
            && self.tokens.is_none()
            && self.auxiliary.full_input() == 0
            && self.auxiliary.output == 0
    }

    async fn failover_error(&self, issue: StreamFailure, client_key: &str) -> Result<Error> {
        let rules = crate::settings::error_rules::active(&self.gateway.store).await?;
        let body = serde_json::to_vec(&serde_json::json!({"error":issue.body()}))?;
        let rule = crate::settings::error_rules::matched(&rules, self.account.platform, 502, &body);
        let error = rule.map_or_else(
            || provider_error(502),
            |rule| rejection::mapped_error(rule, 502, issue.message(), self.account, client_key),
        );
        Ok(error.with_stream_failure(&issue.diagnostic(), self.request_id.as_deref()))
    }

    async fn settle(&mut self, completed: bool) -> Result<()> {
        let meter = paid::chat_meter(
            self.tokens
                .unwrap_or_default()
                .checked_add(self.auxiliary)
                .ok_or_else(upstream)?,
            &self.account.model,
            std::mem::take(&mut self.observed),
            completed,
        );
        paid::persist(
            self.gateway,
            self.claim,
            meter,
            self.account,
            self.start,
            self.first_token,
            self.request_id.as_deref(),
        )
        .await
    }
    pub(super) async fn sync(
        mut self,
        mut resp: reqwest::Response,
        call: &dispatch::Call,
        tools: &response_input::ToolNames,
    ) -> Result<Reply> {
        let mut headers = response_headers(
            resp.headers(),
            &self.gateway.store.8.response_headers,
            self.account,
        );
        headers
            .entry(header::CONTENT_TYPE)
            .or_insert("application/json".parse().unwrap());
        let bytes = tokio::time::timeout(
            Duration::from_secs(120),
            response::read(&mut resp, self.gateway.store.8.response_read_limit()),
        )
        .await
        .map_err(|_| upstream())??;
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| upstream())?;
        if !value["choices"].is_array() {
            return Err(upstream());
        }
        if call.inbound != Inbound::Chat {
            normalize_total(&mut value);
        }
        self.observe(&value)?;
        if call.inbound == Inbound::Chat
            && super::grok::requires_usage(self.account, value.get("model").and_then(Value::as_str))
            && self
                .tokens
                .is_none_or(|t| t.full_input() == 0 && t.output == 0)
        {
            return Ok(Reply::Rejected(super::grok::missing_usage()));
        }
        let bytes = if call.inbound == Inbound::Chat {
            if self.account.chat_reasoning && reasoning::response(&mut value) {
                strip_digests(&mut headers);
                headers.remove(header::CONTENT_LENGTH);
                headers.remove(header::CONTENT_ENCODING);
                serde_json::to_vec(&value)?
            } else {
                bytes
            }
        } else {
            let tokens = self.tokens.ok_or_else(upstream)?;
            let body = if call.inbound == Inbound::Messages {
                messages_reply::completion(&value, call.reply_model(self.claim))?
            } else {
                responses::completion(&value, call.reply_model(self.claim), tokens, tools)
            };
            strip_digests(&mut headers);
            headers.remove(header::CONTENT_LENGTH);
            headers.remove(header::CONTENT_ENCODING);
            headers.insert(
                header::CONTENT_TYPE,
                "application/json; charset=utf-8".parse().unwrap(),
            );
            serde_json::to_vec(&body)?
        };
        self.settle(true).await?;
        Ok(Reply::Accepted(
            (StatusCode::OK, headers, bytes).into_response(),
        ))
    }
    pub(super) async fn stream(
        self,
        resp: reqwest::Response,
        out: &mut Output<'_>,
        deadline: Option<tokio::time::Instant>,
        call: &dispatch::Call,
        tools: &response_input::ToolNames,
    ) -> Result<Reply> {
        let mut state = StreamState {
            released: call.estimate < 65536,
            messages: (call.inbound == Inbound::Messages).then(|| {
                messages_reply::Stream::new(
                    call.reply_model(self.claim),
                    self.gateway.store.8.response_read_limit(),
                )
            }),
            bridge: (call.inbound == Inbound::Responses).then(|| {
                responses::stream::Bridge::new(
                    call.reply_model(self.claim),
                    tools,
                    self.gateway.store.8.response_read_limit(),
                )
            }),
            ..Default::default()
        };
        let result = self
            .read_stream(resp, out, deadline, &mut state, &call.key)
            .await;
        if let Err(error) = &result
            && out.started()
            && !out.finished()
            && let Some(bridge) = &mut state.bridge
        {
            out.send(bridge.failure(error), true).await;
        }
        result
    }
    async fn read_stream(
        mut self,
        mut resp: reqwest::Response,
        out: &mut Output<'_>,
        deadline: Option<tokio::time::Instant>,
        state: &mut StreamState<'_>,
        client_key: &str,
    ) -> Result<Reply> {
        let mut headers = response_headers(
            resp.headers(),
            &self.gateway.store.8.response_headers,
            self.account,
        );
        headers.insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
        headers.remove(header::CONTENT_LENGTH);
        if state.bridge.is_some() || state.messages.is_some() {
            strip_digests(&mut headers);
            headers.remove(header::CONTENT_ENCODING);
            headers.insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
            headers.insert("x-accel-buffering", "no".parse().unwrap());
        }
        out.configure(StatusCode::OK, headers);
        let limits = self.gateway.store.8.sse_limits;
        let idle = self
            .gateway
            .store
            .8
            .stream_timing
            .stream_data_interval_timeout;
        let mut buffer = EventBuffer::new(limits);
        let terminal_frame = 'read: loop {
            let read = async {
                if idle == 0 {
                    return resp.chunk().await.map_err(|e| ReadEnd::from_error(&e));
                }
                tokio::time::timeout(Duration::from_secs(idle), resp.chunk())
                    .await
                    .map_err(|_| ReadEnd::Timeout)?
                    .map_err(|e| ReadEnd::from_error(&e))
            };
            let chunk = match deadline.filter(|_| self.first_token.is_none() && !out.started()) {
                Some(at) => match tokio::time::timeout_at(at, read).await {
                    Err(_) => {
                        let rejection =
                            stream::first_output_timeout(self.gateway, self.account).await?;
                        if self.can_retry(out) {
                            return Err(rejection.error);
                        }
                        self.settle(false).await?;
                        return Err(rejection.error);
                    }
                    Ok(v) => v,
                },
                None => read.await,
            };
            let chunk = match chunk {
                Ok(Some(chunk)) => chunk,
                Ok(None) => {
                    let mut frame = buffer.finish().map_err(|_| upstream())?;
                    if !frame.is_empty() {
                        state.frame(&mut self, &mut frame)?;
                        if state.raw() && state.released {
                            state.flush(out).await?;
                            out.send(frame, false).await;
                            state.forwarded = true;
                        } else {
                            state.stage(&frame).await?;
                        }
                    }
                    if state.silent_stop() && self.can_retry(out) {
                        let error = Error::new(502, "upstream_error", "Upstream returned an empty completion without usage; no fallback account was available")
                            .with_stream_failure("OpenAI upstream returned an empty completion stream with finish_reason=stop and no usage", self.request_id.as_deref());
                        return Ok(Reply::Rejected(rejection::Rejection {
                            error,
                            switch: true,
                            same_account: 0,
                        }));
                    }
                    if !state.ended() {
                        break 'read Err(ReadEnd::Fault(StreamFailure::Truncated));
                    }
                    break 'read Ok(Vec::new());
                }
                Err(end) => break 'read Err(end),
            };
            for part in chunk.split_inclusive(|b| *b == b'\n') {
                let mut complete = buffer.push(part).map_err(|_| upstream())?;
                // The passthrough protocol publishes each SSE line immediately.
                if state.raw() && complete.is_none() && part.ends_with(b"\n") {
                    complete = Some(
                        std::mem::replace(&mut buffer, EventBuffer::new(limits))
                            .finish()
                            .map_err(|_| upstream())?,
                    );
                }
                if let Some(mut frame) = complete {
                    if state.frame(&mut self, &mut frame)? && !state.raw() {
                        break 'read Ok(frame);
                    }
                    if frame.is_empty() {
                        continue;
                    }
                    if state.released {
                        state.flush(out).await?;
                        out.send(frame, false).await;
                        state.forwarded = true;
                        if let Some(bridge) = &mut state.bridge {
                            bridge.delivered();
                        }
                    } else {
                        state.stage(&frame).await?;
                    }
                }
            }
        };
        let mut terminal_frame = match terminal_frame {
            Ok(frame) => frame,
            Err(end) => {
                if state.raw()
                    && matches!(end, ReadEnd::Fault(_))
                    && state.ended()
                    && !state.silent_stop()
                {
                    Vec::new()
                } else {
                    let can_switch = self.can_retry(out);
                    let error = match end {
                        ReadEnd::Fault(issue) if can_switch => {
                            self.failover_error(issue, client_key).await?
                        }
                        ReadEnd::Fault(issue) => issue.chat_error(self.request_id.as_deref()),
                        ReadEnd::Timeout => upstream().with_upstream_status(502),
                    };
                    if can_switch {
                        return Ok(Reply::Rejected(rejection::Rejection {
                            error,
                            switch: true,
                            same_account: 0,
                        }));
                    }
                    // Once output is committed, retain only the observed meter.
                    // A caller that has gone away receives no additional frame.
                    self.settle(false).await?;
                    if !out.connected() {
                        return Err(Error::new(499, "api_error", "Client disconnected"));
                    }
                    return Err(error);
                }
            }
        };
        let trailer = if let Some(bridge) = &mut state.bridge {
            bridge.finish(state.done)
        } else if let Some(messages) = state.messages.take() {
            messages.finish(state.done, self.tokens)
        } else {
            Ok(Vec::new())
        };
        match trailer {
            Ok(bytes) => terminal_frame.extend(bytes),
            Err(error) => {
                self.settle(false).await?;
                return Err(error);
            }
        }
        self.settle(true).await?;
        state.flush(out).await?;
        out.send(terminal_frame, true).await;
        Ok(Reply::Streamed(out.status().as_u16()))
    }
}

fn normalize_total(value: &mut Value) {
    // The Chat bridge treats a zero total as unspecified and derives it from the two counts.
    if value["usage"]["total_tokens"].as_u64() == Some(0)
        && let Some(usage) = value["usage"].as_object_mut()
    {
        usage.remove("total_tokens");
    }
}

#[derive(Clone, Copy)]
enum ReadEnd {
    Fault(StreamFailure),
    Timeout,
}
impl ReadEnd {
    fn from_error(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Fault(StreamFailure::read(Some(error)))
        }
    }
}

#[derive(Default)]
struct StreamState<'a> {
    messages: Option<messages_reply::Stream>,
    bridge: Option<responses::stream::Bridge<'a>>,
    done: bool,
    terminal: bool,
    stop: bool,
    released: bool,
    pending: stream::stage::Stage,
    saw_data: bool,
    forwarded: bool,
}
impl StreamState<'_> {
    fn raw(&self) -> bool {
        self.bridge.is_none() && self.messages.is_none()
    }
    fn silent_stop(&self) -> bool {
        !self.released && self.stop
    }
    fn ended(&self) -> bool {
        self.terminal || self.raw() && !self.saw_data && self.forwarded
    }
    fn frame(&mut self, receipt: &mut Receipt<'_>, frame: &mut Vec<u8>) -> Result<bool> {
        let text = if self.raw() {
            String::from_utf8_lossy(frame)
        } else {
            std::borrow::Cow::Borrowed(std::str::from_utf8(frame).map_err(|_| upstream())?)
        };
        let mut done = false;
        let mut transformed = Vec::new();
        let mut copied = 0;
        for line in text.lines() {
            if let Some(kind) = line.strip_prefix("event:") {
                self.released |= matches!(kind.trim(), "error" | "response.failed")
                    || kind.contains("reasoning");
            }
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            self.saw_data = true;
            if data == "[DONE]" {
                self.terminal = true;
                done = true;
                if self.raw() {
                    continue;
                }
                break;
            }
            if data.is_empty() {
                continue;
            }
            let mut v: Value = match serde_json::from_str(data) {
                Ok(value) => value,
                Err(_) if self.raw() => continue,
                Err(_) => return Err(upstream()),
            };
            if self.bridge.is_some() || self.messages.is_some() {
                normalize_total(&mut v);
            }
            if self.raw() && receipt.account.chat_reasoning && reasoning::response(&mut v) {
                // Keep comments, event metadata, line endings and [DONE] byte-for-byte.
                let offset = data.as_ptr() as usize - text.as_ptr() as usize;
                transformed.extend_from_slice(&text.as_bytes()[copied..offset]);
                serde_json::to_writer(&mut transformed, &v)?;
                copied = offset + data.len();
            }
            receipt.observe(&v)?;
            let choices = v["choices"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let usage = v["usage"].is_object();
            let starts = if let Some(messages) = &mut self.messages {
                transformed.extend(messages.chunk(&v)?);
                !choices.is_empty()
            } else if let Some(bridge) = &mut self.bridge {
                transformed.extend(bridge.chunk(&v, receipt.tokens)?);
                choices.iter().any(|c| {
                    let d = &c["delta"];
                    d["content"].is_string()
                        || d["reasoning_content"].is_string()
                        || d["reasoning"].is_string()
                        || d["tool_calls"]
                            .as_array()
                            .is_some_and(|calls| !calls.is_empty())
                })
            } else {
                !(usage && choices.is_empty())
            };
            if starts {
                receipt.first_token.get_or_insert_with(|| {
                    super::timings::first_token();
                    receipt.start.elapsed().as_millis() as i64
                });
            }
            self.terminal |= usage;
            self.released |= usage || !v["error"].is_null();
            for choice in choices {
                let delta = &choice["delta"];
                self.released |= delta["content"].as_str().is_some_and(|s| !s.is_empty())
                    || [
                        "tool_calls",
                        "function_call",
                        "reasoning",
                        "reasoning_content",
                        "reasoning_summary",
                    ]
                    .iter()
                    .any(|k| delta.get(*k).is_some());
                if let Some(reason) = choice["finish_reason"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.terminal = true;
                    self.stop = reason == "stop";
                    self.released |= !self.stop;
                }
            }
        }
        self.done |= done;
        if copied != 0 {
            transformed.extend_from_slice(&text.as_bytes()[copied..]);
        }
        if copied != 0 || self.bridge.is_some() || self.messages.is_some() {
            *frame = transformed;
        }
        Ok(done)
    }
    async fn stage(&mut self, frame: &[u8]) -> Result<()> {
        if self.pending.push(frame).await.map_err(|_| upstream())? {
            Ok(())
        } else {
            Err(upstream())
        }
    }
    async fn flush(&mut self, out: &mut Output<'_>) -> Result<()> {
        std::mem::take(&mut self.pending).commit(out).await
    }
}
