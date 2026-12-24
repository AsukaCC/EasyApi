mod client_tools;
pub(in crate::personal_keys::gateway::responses_ws) use client_tools::Restorer;
pub(super) mod failure;
pub(super) mod stage;
mod terminal;
use super::provider_messages::responses_reply;
use super::rejection::Rejection;
use super::{Claim, Gateway, Inbound, Result, paid, strip_digests, upstream};
use crate::personal_keys::gateway::messages::stream::{Output, framing::EventBuffer};
use crate::personal_keys::gateway::stream_read::Failure as ReadFailure;
use axum::http::{HeaderMap, StatusCode};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

enum ChatOutput {
    Codex(Box<super::super::codex_adapter::ChatStream>),
    Standard(super::chat_bridge::Chunks),
}

impl ChatOutput {
    fn encode(&mut self, event: &Value, terminal: bool) -> Result<Vec<u8>> {
        match self {
            Self::Codex(encoder) => encoder.encode(event, terminal).ok_or_else(upstream),
            Self::Standard(encoder) => Ok(encoder.encode(event, terminal)),
        }
    }
}

enum Frame {
    Prelude,
    Output,
    Done,
    Rejected(Rejection),
}

// Only a known-zero observation is safe to replay. Nested detail counters
// and malformed usage cannot be treated as evidence of a free attempt.
pub(super) fn has_usage(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Number(n) => n.as_u64() != Some(0),
        Value::Object(o) => o.values().any(has_usage),
        _ => true,
    }
}

pub(super) struct Events<'a> {
    tools: Option<client_tools::Restorer<'a>>,
    chat: Option<ChatOutput>,
    messages: Option<responses_reply::Stream>,
    observed: crate::personal_keys::gateway::response_model::Observation,
    gateway: &'a Gateway,
    claim: &'a Claim,
    account: &'a super::super::Account,
    call: &'a mut super::dispatch::Call,
    pending: stage::Stage,
    committed: bool,
    saw_usage: bool,
    pending_quota: Option<Rejection>,
    start: Instant,
    id: Option<String>,
    upstream_id: Option<String>,
    first_ms: Option<i64>,
    terminal: bool,
    created_at: Option<i64>,
    output: terminal::Output,
    diagnostic: Option<super::Error>,
}
impl<'a> Events<'a> {
    pub(super) fn new(
        gateway: &'a Gateway,
        claim: &'a Claim,
        account: &'a super::super::Account,
        call: &'a mut super::dispatch::Call,
        start: Instant,
        upstream_id: Option<String>,
        names: &'a super::response_input::ToolNames,
    ) -> Self {
        Self {
            tools: names
                .active()
                .then(|| client_tools::Restorer::new(names, gateway.store.8.sse_limits.event())),
            chat: (call.inbound == Inbound::Chat).then(|| {
                let include_usage = call
                    .original
                    .get("stream_options")
                    .and_then(|o| o["include_usage"].as_bool())
                    == Some(true);
                if super::super::codex_adapter::uses_adapter(account) {
                    ChatOutput::Codex(Box::new(super::super::codex_adapter::ChatStream::new(
                        &claim.id,
                        start,
                        call.reply_model(claim),
                        include_usage,
                    )))
                } else {
                    let mut chunks = super::chat_bridge::Chunks::new(
                        call.reply_model(claim),
                        account.platform == "grok" || include_usage,
                    );
                    chunks.xai = account.platform == "grok";
                    ChatOutput::Standard(chunks)
                }
            }),
            messages: (call.inbound == Inbound::Messages).then(|| {
                responses_reply::Stream::new(
                    gateway.store.8.response_read_limit(),
                    account.platform == "grok",
                )
            }),
            gateway,
            claim,
            account,
            call,
            observed: super::super::super::response_model::Observation::for_responses(claim),
            pending: stage::Stage::default(),
            committed: false,
            saw_usage: false,
            pending_quota: None,
            start,
            upstream_id,
            id: None,
            first_ms: None,
            terminal: false,
            created_at: None,
            output: terminal::Output::new(gateway.store.8.sse_limits.event()),
            diagnostic: None,
        }
    }
    fn can_retry_disconnect(&self) -> bool {
        self.messages.is_none()
            && !self.committed
            && !self.saw_usage
            && self.pending_quota.is_none()
    }
    async fn settle_incomplete_chat(&mut self) -> Result<()> {
        // The Responses contract reports billable token counters at the terminal
        // event. Leave a nonterminal positive observation for reconciliation.
        if !self.saw_usage {
            let meter = paid::chat_meter(
                Default::default(),
                &self.account.model,
                std::mem::take(&mut self.observed),
                false,
            );
            paid::persist(
                self.gateway,
                self.claim,
                meter,
                self.account,
                self.start,
                self.first_ms,
                self.upstream_id.as_deref(),
            )
            .await?;
        }
        Ok(())
    }
    fn standalone_quota(&mut self) -> Option<Frame> {
        if self.committed || self.saw_usage || self.terminal {
            return None;
        }
        self.pending_quota.take().map(Frame::Rejected)
    }
    // Settle before exposing completion, even if the caller dropped the response body.
    async fn frame(
        &mut self,
        bytes: &mut Vec<u8>,
        started: bool,
        headers: &HeaderMap,
    ) -> Result<Frame> {
        let text = std::str::from_utf8(bytes).map_err(|_| upstream())?;
        if self.account.platform == "grok" && super::grok::billing_ping(text) {
            bytes.clear();
            bytes.extend_from_slice(b": ping\n\n");
            return Ok(Frame::Prelude);
        }
        let mut lines = text
            .lines()
            .filter_map(|s| s.strip_prefix("data:"))
            .map(str::trim_start);
        let Some(first) = lines.next() else {
            if self.call.inbound != Inbound::Responses {
                bytes.clear();
            }
            return Ok(Frame::Prelude);
        };
        let mut data = std::borrow::Cow::Borrowed(first);
        for line in lines {
            let joined = data.to_mut();
            joined.push('\n');
            joined.push_str(line);
        }
        if data.trim() == "[DONE]" {
            if let Some(rejection) = self.standalone_quota() {
                return Ok(rejection);
            }
            if self.chat.is_some() && !self.terminal {
                self.settle_incomplete_chat().await?;
                return Err(upstream().with_upstream_status(502));
            }
            return self.terminal.then_some(Frame::Done).ok_or_else(upstream);
        }
        let mut event: Value = serde_json::from_str(&data).map_err(|_| upstream())?;
        let normalized = crate::responses_sse::normalize_frame(text, &mut event);
        if self.account.platform == "grok" {
            self.observed.searches.observe_mapped(&event, true, |item| {
                self.tools.as_ref()?.names.search_item(item)
            });
            self.saw_usage |= self.observed.searches.count() > 0;
        }
        self.observed
            .openai(&event, |name| self.account.echoes_credential(name));
        self.saw_usage |= self.observed.has_images();
        if self.messages.is_some() {
            responses_reply::normalize_event(&mut event);
        }
        let kind = event["type"].as_str().ok_or_else(upstream)?;
        if self.terminal {
            return Err(upstream());
        }
        super::buffered::track_response_id(&mut self.id, &event)?;
        // Explicit terminal usage takes precedence over replaying a chargeable attempt.
        let response = &event["response"];
        for usage in [event.get("usage"), response.get("usage")]
            .into_iter()
            .flatten()
        {
            self.saw_usage |= has_usage(usage);
        }
        let failure = if matches!(kind, "response.failed" | "error") {
            Some(failure::Failure::parse(
                &event,
                self.account.platform == "grok",
            )?)
        } else {
            None
        };
        if failure.is_some() && self.account.platform == "openai" {
            let signal = super::super::signals::Signals::new(data.as_bytes(), &event);
            if let Some(status) = signal.ws_status() {
                signal
                    .observe(self.gateway, self.account, status, headers)
                    .await?;
            }
            if !super::super::http_bridge::no_meter_or_output(&event) && !self.saw_usage {
                return Err(upstream());
            }
        }
        // xAI can send an error announcement before its metered response.failed.
        // Wait for the terminal record or a clean end of stream before releasing the reservation.
        let quota_notice = failure
            .as_ref()
            .filter(|f| self.account.platform == "grok" && kind == "error" && f.rate_limited());
        if !started && let Some(quota) = quota_notice {
            self.pending_quota = Some(quota.quota_error(headers, self.call.retry_after_cap));
            bytes.clear();
            return Ok(Frame::Prelude);
        }
        if failure.is_some()
            && quota_notice.is_none()
            && self.observed.searches.count() > 0
            && response["usage"].is_null()
        {
            // A completed search makes the attempt billable. Keep its reservation for reconciliation
            // if the provider never sends verifiable terminal token counters.
            return Err(upstream());
        }
        if !started && !self.saw_usage {
            if let Some(failure) = &failure
                && let Some(rejection) = failure.early(self, headers).await?
            {
                return Ok(Frame::Rejected(if rejection.switch {
                    self.pending_quota.take().unwrap_or(rejection)
                } else {
                    rejection
                }));
            }
            if self.messages.is_none()
                && matches!(kind, "response.completed" | "response.done")
                && response.get("usage").is_none()
                && event.get("usage").is_none()
                && response.get("error").is_none()
                && event.get("error").is_none()
                && response["output"].as_array().is_none_or(Vec::is_empty)
            {
                return Err(failure::disconnected());
            }
        }
        let starts = super::super::progress::starts_output(kind, &event);
        if paid::starts_ttft(self.call.semantic_ttft, kind, &event)
            || self.call.semantic_ttft && kind == "response.failed"
        {
            self.first_ms.get_or_insert_with(|| {
                super::timings::first_token();
                self.start.elapsed().as_millis() as i64
            });
        }
        if self.call.inbound == Inbound::Responses {
            self.output.observe(kind, &event, data.len());
        }
        let mut restored = None;
        if matches!(
            kind,
            "response.completed"
                | "response.done"
                | "response.incomplete"
                | "response.failed"
                | "response.cancelled"
                | "response.canceled"
        ) {
            let resp = &event["response"];
            let final_usage = resp
                .get("usage")
                .filter(|v| !v.is_null())
                .unwrap_or(&event["usage"]);
            if kind != "response.failed"
                || self.observed.has_images()
                || !resp["usage"].is_null()
                || self.chat.is_some() && !final_usage.is_null()
            {
                let meter = if self.chat.is_some() {
                    super::chat_bridge::meter(
                        final_usage,
                        self.saw_usage,
                        resp["status"] == "completed",
                        self.claim,
                        self.account,
                        std::mem::take(&mut self.observed),
                    )?
                } else {
                    super::verify_terminal(resp, Some(kind))?;
                    paid::responses_meter(
                        resp,
                        self.claim,
                        self.account,
                        std::mem::take(&mut self.observed),
                    )?
                };
                paid::persist(
                    self.gateway,
                    self.claim,
                    meter,
                    self.account,
                    self.start,
                    self.first_ms,
                    self.upstream_id.as_deref(),
                )
                .await?;
            }
            if !started
                && self.saw_usage
                && !resp["usage"].is_null()
                && let Some(failure) = &failure
                && let Some(rejection) = failure.early(self, headers).await?
            {
                return Ok(Frame::Rejected(rejection));
            }
            if !started && let Some(quota) = self.pending_quota.take() {
                if self.saw_usage && resp["usage"].is_null() {
                    return Err(upstream());
                }
                return Ok(Frame::Rejected(quota));
            }
            if self.call.inbound == Inbound::Responses && kind != "response.failed" {
                restored = self.output.finish(&resp["output"])?;
            }
            self.terminal = true;
        }
        if self.call.inbound != Inbound::Responses {
            if let Some(failure) = failure {
                if self.saw_usage
                    && (!self.terminal || response["usage"].is_null() && event["usage"].is_null())
                {
                    return Err(upstream());
                }
                let rejection = failure.buffered(
                    self.account,
                    &self.call.key,
                    headers,
                    self.saw_usage || started,
                    self.call.retry_after_cap,
                );
                if !started {
                    return Ok(Frame::Rejected(rejection));
                }
                self.terminal = true;
                *bytes = if self.messages.is_some() {
                    format!("event: error\ndata: {}\n\n", rejection.error.http_body()).into_bytes()
                } else {
                    format!(
                        "data: {}\n\ndata: [DONE]\n\n",
                        rejection.error.responses_body()
                    )
                    .into_bytes()
                };
                self.diagnostic = Some(rejection.error);
                return Ok(Frame::Done);
            }
            *bytes = match (&mut self.messages, &mut self.chat) {
                (Some(messages), _) => messages.encode(
                    &event,
                    self.call.reply_model(self.claim),
                    self.id.as_deref(),
                    self.terminal,
                )?,
                (_, Some(chat)) => {
                    if let Some(tools) = &self.tools {
                        let mut restored = event.clone();
                        tools.names.restore_payload(&mut restored);
                        chat.encode(&restored, self.terminal)?
                    } else {
                        chat.encode(&event, self.terminal)?
                    }
                }
                _ => unreachable!("converted client protocol"),
            };
            if self.terminal
                && let Some(turn) = &self.call.continuation
            {
                turn.accept(response);
            }
            return Ok(if self.terminal {
                Frame::Done
            } else if !bytes.is_empty()
                && (self.messages.is_some()
                    || kind != "response.created"
                    || self.call.estimate < 65536)
            {
                Frame::Output
            } else {
                Frame::Prelude
            });
        }
        let remap = event["response"]["model"]
            .as_str()
            .is_some_and(|m| self.call.remap_response(self.claim, self.account, m));
        let remap_root = self.claim.platform == "grok"
            && self.claim.channel_model.is_some()
            && event["model"]
                .as_str()
                .is_some_and(|m| self.call.remap_response(self.claim, self.account, m));
        let stamp =
            super::super::missing_created_at(&mut self.created_at, kind, &event["response"]);
        let refused = failure.as_ref().is_some_and(|f| f.content_refusal);
        let dirty = normalized
            || remap
            || remap_root
            || failure.is_some()
            || stamp.is_some()
            || restored.is_some();
        if dirty {
            let kind = kind.to_owned();
            if let Some(items) = restored {
                event["response"]["output"] = items;
            }
            if let Some(time) = stamp {
                event["response"]["created_at"] = time.into();
            }
            if remap_root {
                event["model"] = json!(self.call.reply_model(self.claim));
            }
            if remap {
                event["response"]["model"] = json!(self.call.reply_model(self.claim));
            }
            if let Some(failure) = failure {
                if kind == "response.failed" || failure.capacity || refused {
                    self.diagnostic = Some(failure.diagnostic());
                }
                failure.sanitize(&mut event, self, started);
            }
        }
        if let Some(tools) = &mut self.tools {
            let original_type = event["type"].as_str().unwrap_or_default().to_owned();
            if let Some(restored) = tools.restore(&mut event, dirty, self.terminal)? {
                if restored.is_empty() {
                    bytes.clear();
                    // Release staged tool items when argument generation starts so a
                    // disconnect cannot replay an attempt which already produced output.
                    return Ok(if starts {
                        Frame::Output
                    } else {
                        Frame::Prelude
                    });
                }
                let mut encoded = Vec::new();
                for e in restored {
                    let new_name = e["type"].as_str().filter(|name| *name != original_type);
                    encoded.extend(terminal::encode_data(text, &e, new_name)?);
                }
                *bytes = encoded;
            }
        } else if dirty {
            *bytes = terminal::replace_data(text, &event)?;
        }
        Ok(if refused {
            self.terminal = true;
            Frame::Done
        } else if starts {
            Frame::Output
        } else {
            Frame::Prelude
        })
    }

    async fn emit(
        &mut self,
        out: &mut Output<'_>,
        frame: Vec<u8>,
        headers: &HeaderMap,
        status: StatusCode,
    ) -> Result<Option<Frame>> {
        let text = std::str::from_utf8(&frame).map_err(|_| upstream())?;
        let cuts = terminal::adjacent_boundaries(text);
        if cuts.is_empty() {
            return self.emit_one(out, frame, headers, status).await;
        }
        let mut start = 0;
        for boundary in cuts.into_iter().chain(std::iter::once(frame.len())) {
            let mut part = frame[start..boundary].to_vec();
            if !part.ends_with(b"\n\n") && !part.ends_with(b"\n\r\n") {
                if !part.ends_with(b"\n") {
                    part.push(b'\n');
                }
                if part.ends_with(b"\r\n") {
                    part.push(b'\r');
                }
                part.push(b'\n');
            }
            if let Some(result) = self.emit_one(out, part, headers, status).await? {
                return Ok(Some(result));
            }
            start = boundary;
        }
        Ok(None)
    }

    async fn emit_one(
        &mut self,
        out: &mut Output<'_>,
        mut frame: Vec<u8>,
        headers: &HeaderMap,
        status: StatusCode,
    ) -> Result<Option<Frame>> {
        let started = self.committed || self.messages.is_some() && out.started();
        let decision = self.frame(&mut frame, started, headers).await?;
        match decision {
            Frame::Rejected(_) => return Ok(Some(decision)),
            Frame::Prelude if frame.is_empty() => (),
            Frame::Prelude if !self.committed => {
                if !self.pending.push(&frame).await.map_err(|_| upstream())? {
                    if !self.can_retry_disconnect() {
                        return Err(upstream());
                    }
                    return Err(failure::disconnected());
                }
            }
            _ => {
                if !self.committed {
                    self.committed = true;
                    let mut selected_headers = super::response_headers(
                        headers,
                        &self.gateway.store.8.response_headers,
                        self.account,
                    );
                    strip_digests(&mut selected_headers);
                    if self.call.inbound != Inbound::Responses || self.tools.is_some() {
                        selected_headers.remove(axum::http::header::CONTENT_LENGTH);
                        selected_headers.remove(axum::http::header::CONTENT_ENCODING);
                        selected_headers.insert(
                            axum::http::header::CONTENT_TYPE,
                            "text/event-stream".parse().unwrap(),
                        );
                    }
                    out.configure(status, selected_headers);
                    self.call.original.clear();
                    std::mem::take(&mut self.pending).commit(out).await?;
                }
                let done = matches!(decision, Frame::Done);
                out.send(frame, done).await;
                if done {
                    return Ok(Some(Frame::Done));
                }
            }
        }
        Ok(None)
    }
}

async fn account_timeout(g: &Gateway, account: &super::super::Account) -> Result<()> {
    crate::accounts::stream_timeout::observe(
        &g.store,
        &account.id,
        &account.credential_tag,
        &account.model,
    )
    .await
    .map_err(|_| super::Error::storage())
}

pub(super) async fn first_output_timeout(
    g: &Gateway,
    account: &super::super::Account,
) -> Result<Rejection> {
    account_timeout(g, account).await?;
    Ok(Rejection {
        error: super::provider_error(504).with_upstream_status(504),
        switch: false,
        same_account: 0,
    })
}

pub(super) async fn forward(
    mut events: Events<'_>,
    mut response: reqwest::Response,
    out: &mut Output<'_>,
    deadline: Option<tokio::time::Instant>,
) -> Result<Option<Rejection>> {
    let g = events.gateway;
    let limits = g.store.8.sse_limits;
    let source_headers = response.headers().clone();
    let status = response.status();
    let mut buffer = EventBuffer::new(limits);
    let idle = match (
        events.account.platform,
        g.store.8.stream_timing.stream_data_interval_timeout,
    ) {
        ("grok", 0) => 180,
        (_, configured) => configured,
    };
    let ping = g.store.8.stream_timing.stream_keepalive_interval;
    let mut last_write = tokio::time::Instant::now();
    let result = async {
        let end = 'read: loop {
            let read = async {
                if idle == 0 {
                    return Ok(response.chunk().await);
                }
                tokio::time::timeout(Duration::from_secs(idle), response.chunk()).await
            };
            tokio::pin!(read);
            let read = loop {
                tokio::select! {
                    biased;
                    _ = async {
                        if let Some(at) = deadline {
                            tokio::time::sleep_until(at).await;
                        } else {
                            std::future::pending().await
                        }
                    }, if !events.committed => {
                        let rejection = first_output_timeout(g, events.account).await?;
                        return Err(rejection.error);
                    }
                    _ = tokio::time::sleep_until(last_write + Duration::from_secs(ping)),
                        if ping > 0 && buffer.is_empty() && out.connected() => {
                        let frame = if events.messages.is_some() {
                            b"event: ping\ndata: {\"type\":\"ping\"}\n\n".as_slice()
                        } else { b":\n\n" };
                        out.send(frame.to_vec(), false).await;
                        last_write = tokio::time::Instant::now();
                    }
                    read = &mut read => break read,
                }
            };
            let chunk = match read {
                Ok(Ok(chunk)) => chunk,
                Ok(Err(cause)) if events.chat.is_some() => {
                    let issue = ReadFailure::read(Some(&cause));
                    let error = if out.connected() {
                        super::Error::new(502, issue.code(), issue.message())
                            .with_stream_failure(issue.message(), events.upstream_id.as_deref())
                    } else {
                        super::Error::new(499, "api_error", "Client disconnected")
                    };
                    events.settle_incomplete_chat().await?;
                    return Err(error);
                }
                Ok(Err(_)) if events.can_retry_disconnect() => {
                    return Err(failure::disconnected());
                }
                Ok(Err(_)) => return Err(upstream()),
                Err(_) if events.account.platform == "grok" => {
                    if out.connected() {
                        crate::accounts::stream_timeout::grok_idle(&g.store, events.account)
                            .await
                            .map_err(|_| super::Error::storage())?;
                        if buffer.is_empty() && events.can_retry_disconnect() {
                            return Err(failure::disconnected());
                        }
                    }
                    return Err(upstream());
                }
                Err(_) => {
                    account_timeout(g, events.account).await?;
                    return Err(upstream());
                }
            };
            let Some(chunk) = chunk else {
                let frame = buffer.finish().map_err(|_| upstream())?;
                if !frame.is_empty()
                    && let Some(end) = events.emit(out, frame, &source_headers, status).await?
                {
                    break end;
                }
                if let Some(rejection) = events.standalone_quota() {
                    break rejection;
                }
                if events.terminal {
                    out.send(Vec::new(), true).await;
                    break Frame::Done;
                }
                if events.chat.is_some() {
                    events.settle_incomplete_chat().await?;
                    return Err(upstream().with_upstream_status(502));
                }
                if events.can_retry_disconnect() {
                    return Err(failure::disconnected());
                }
                return Err(upstream());
            };
            for part in chunk.split_inclusive(|b| *b == b'\n') {
                // Bound an incomplete first frame as well as the completed metadata frames.
                if !events.committed
                    && buffer.buffered().saturating_add(part.len()) > stage::MAX_BYTES + 64
                {
                    if !events.can_retry_disconnect() {
                        return Err(upstream());
                    }
                    return Err(failure::disconnected());
                }
                let frame = match buffer.push(part) {
                    Ok(value) => value,
                    Err(()) if events.can_retry_disconnect() => {
                        return Err(failure::disconnected());
                    }
                    Err(()) => return Err(upstream()),
                };
                if let Some(frame) = frame {
                    if let Some(end) = events.emit(out, frame, &source_headers, status).await? {
                        break 'read end;
                    }
                    if events.committed {
                        last_write = tokio::time::Instant::now();
                    }
                }
            }
            if events.terminal {
                out.send(Vec::new(), true).await;
                break Frame::Done;
            }
        };
        Ok(match end {
            Frame::Rejected(r) => Some(r),
            _ => None,
        })
    }
    .await;
    if events.terminal
        && let Some(mut error) = events.diagnostic
    {
        if result.is_err() {
            out.send(Vec::new(), true).await;
        }
        error.0 = status.as_u16();
        return Err(error);
    }
    match result {
        Err(err) if events.messages.is_some() => Err(err.with_upstream_status(502)),
        Err(_) if events.terminal => {
            out.send(Vec::new(), true).await;
            Ok(None)
        }
        Err(err) if events.committed && events.chat.is_some() => {
            Err(if err.upstream_status().is_some() || err.0 == 499 {
                err
            } else {
                err.with_upstream_status(502)
            })
        }
        Err(err) if events.committed => {
            let err = err.with_upstream_status(502);
            let fallback = format!("resp_{}", events.claim.id.replace('-', ""));
            let id = events
                .tools
                .as_ref()
                .and(events.id.as_deref())
                .unwrap_or(&fallback);
            write_failure(
                out,
                id,
                events.call.reply_model(events.claim),
                &err,
                events.created_at,
                events.tools.as_ref().and_then(|t| t.next),
            )
            .await;
            Err(err)
        }
        result => result,
    }
}

pub(super) async fn write_failure(
    out: &mut Output<'_>,
    id: &str,
    model: &str,
    error: &super::Error,
    created_at: Option<i64>,
    sequence: Option<i64>,
) {
    let doc = error.responses_body();
    let payload = &doc["error"];
    let mut failed = json!({"type":"response.failed","response":{
        "id":id,"object":"response",
        "created_at":created_at.unwrap_or_else(super::super::timestamp),
        "model":model,"status":"failed","output":[],
        "error":{"code":payload["code"].as_str().unwrap_or(error.1),"message":payload["message"].as_str().unwrap_or("Upstream response unavailable")}
    }});
    if let Some(n) = sequence {
        failed["sequence_number"] = n.into();
    }
    out.send(
        format!("event: response.failed\ndata: {failed}\n\n").into_bytes(),
        true,
    )
    .await;
}
