use super::super::response_model::Observation;
use super::{Error, Result, restore_response, stream_counters, upstream};
use axum::{
    body::Body,
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use serde_json::Value;
use std::{
    borrow::Cow,
    io,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};
pub(in crate::personal_keys::gateway) mod framing;
use framing::EventBuffer;
#[cfg(test)]
mod limits_tests;

struct Frame {
    bytes: Vec<u8>,
    last: bool,
    weight: usize,
}
// Keep the HTTP status mutable until the first event (including a keepalive).
struct PendingHead<'a> {
    head: &'a mut Option<oneshot::Sender<Response>>,
    headers: HeaderMap,
    input: mpsc::Receiver<Frame>,
    consumed: watch::Sender<usize>,
}
pub(in crate::personal_keys::gateway) struct Output<'a> {
    head: Option<PendingHead<'a>>,
    consumed: watch::Receiver<usize>,
    sent: usize,
    byte_limit: usize,
    frames: Option<mpsc::Sender<Frame>>,
    status: StatusCode,
    finished: bool,
    pub(in crate::personal_keys::gateway) business_output: bool,
}

impl<'a> Output<'a> {
    pub(in crate::personal_keys::gateway) fn new(
        status: StatusCode,
        headers: HeaderMap,
        head: &'a mut Option<oneshot::Sender<Response>>,
        byte_limit: usize,
    ) -> Self {
        let (frames, input) = mpsc::channel(16);
        let (ack, consumed) = watch::channel(0);
        Self {
            head: Some(PendingHead {
                head,
                headers,
                input,
                consumed: ack,
            }),
            byte_limit,
            consumed,
            sent: 0,
            frames: Some(frames),
            status,
            finished: false,
            business_output: false,
        }
    }
    pub(in crate::personal_keys::gateway) fn started(&self) -> bool {
        self.head.is_none()
    }
    pub(in crate::personal_keys::gateway) fn configure(
        &mut self,
        status: StatusCode,
        headers: HeaderMap,
    ) {
        if let Some(pending) = self.head.as_mut() {
            self.status = status;
            pending.headers = headers;
        }
    }
    pub(in crate::personal_keys::gateway) fn finished(&self) -> bool {
        self.finished
    }
    pub(in crate::personal_keys::gateway) fn status(&self) -> StatusCode {
        self.status
    }
    pub(in crate::personal_keys::gateway) async fn closed(&mut self) {
        if let Some(pending) = self.head.as_mut() {
            if let Some(head) = pending.head.as_mut() {
                head.closed().await;
            }
        } else if let Some(sender) = &self.frames {
            sender.closed().await;
        }
    }
    pub(in crate::personal_keys::gateway) fn connected(&self) -> bool {
        self.head
            .as_ref()
            .is_none_or(|p| p.head.as_ref().is_some_and(|h| !h.is_closed()))
            && self.frames.as_ref().is_some_and(|s| !s.is_closed())
    }
    pub(in crate::personal_keys::gateway) fn open(&mut self) {
        self.open_as(None);
    }
    pub(in crate::personal_keys::gateway) fn open_as(
        &mut self,
        content_type: Option<axum::http::HeaderValue>,
    ) {
        if let Some(pending) = self.head.take()
            && let Some(head) = pending.head.take()
        {
            let mut response = response(
                self.status,
                pending.headers,
                pending.input,
                pending.consumed,
            );
            if let Some(value) = content_type {
                response.headers_mut().insert(header::CONTENT_TYPE, value);
            }
            let _ = head.send(response);
        }
    }
    pub(in crate::personal_keys::gateway) async fn send(&mut self, bytes: Vec<u8>, last: bool) {
        self.business_output |= last
            || !bytes
                .split(|&b| b == b'\n')
                .all(|line| line.is_empty() || line.starts_with(b":"));
        self.finished |= last;
        self.open();
        let Some(sender) = &self.frames else { return };
        let weight = bytes.len().min(self.byte_limit);
        let queued = async {
            // Only this task enqueues. The body acknowledges bytes on dequeue.
            // Wrapping totals also work for streams longer than usize::MAX.
            self.consumed
                .wait_for(|read| self.sent.wrapping_sub(*read) <= self.byte_limit - weight)
                .await
                .map_err(|_| ())?;
            sender
                .send(Frame {
                    bytes,
                    last,
                    weight,
                })
                .await
                .map_err(|_| ())
        };
        if matches!(
            tokio::time::timeout(Duration::from_secs(30), queued).await,
            Ok(Ok(()))
        ) {
            self.sent = self.sent.wrapping_add(weight);
        } else {
            self.frames = None;
        }
    }
    async fn error(&mut self, mut error: Error) -> Error {
        if self.started() {
            let body = error.http_body();
            self.send(format!("data: {body}\n\n").into_bytes(), true)
                .await;
            error.0 = self.status.as_u16();
        }
        error
    }
    pub(super) async fn translated_error(
        &mut self,
        mut error: Error,
        reason: &'static str,
    ) -> Error {
        if self.started() {
            let data = serde_json::json!({"error":reason});
            self.send(format!("event: error\ndata: {data}\n\n").into_bytes(), true)
                .await;
            error.0 = self.status.as_u16();
        }
        error
    }
}

pub(super) struct Completed<'a> {
    pub observed: Observation,
    pub message: Value,
    pub first_ms: Option<i64>,
    pub(super) failure: Option<Error>,
    trailer: Option<Vec<u8>>,
    output: Output<'a>,
}
impl<'a> Completed<'a> {
    pub(super) fn translated(
        output: Output<'a>,
        message: Value,
        observed: Observation,
        first_ms: Option<i64>,
        trailer: Vec<u8>,
    ) -> Self {
        Self {
            output,
            message,
            observed,
            first_ms,
            trailer: Some(trailer),
            failure: None,
        }
    }

    pub async fn finish(mut self) -> Result<()> {
        if let Some(error) = self.failure {
            return Err(self.output.error(error).await);
        }
        self.output
            .send(self.trailer.unwrap_or_default(), true)
            .await;
        Ok(())
    }
    pub async fn settlement_failed(mut self) -> Error {
        if self.trailer.is_some() {
            self.output
                .translated_error(generic_failure(), "settlement_failed")
                .await
        } else {
            self.output.error(generic_failure()).await
        }
    }
}

fn generic_failure() -> Error {
    Error::new(502, "upstream_error", "Upstream request failed")
}

enum Stop {
    MissingTerminal,
    Timeout,
    Read(&'static str),
    Oversized,
    Invalid,
    Provider(String),
}
fn transport_reason(error: &reqwest::Error) -> &'static str {
    use std::error::Error as _;
    if error.is_timeout() {
        return "deadline exceeded";
    }
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io_error) = err.downcast_ref::<io::Error>() {
            match io_error.kind() {
                io::ErrorKind::UnexpectedEof => return "unexpected EOF",
                io::ErrorKind::ConnectionReset => return "connection reset by peer",
                io::ErrorKind::ConnectionAborted => return "connection aborted",
                io::ErrorKind::TimedOut => return "connection timed out",
                io::ErrorKind::BrokenPipe => return "broken pipe",
                io::ErrorKind::ConnectionRefused => return "connection refused",
                _ => (),
            }
        }
        cause = err.source();
    }
    "upstream connection error"
}

impl From<Error> for Stop {
    fn from(_: Error) -> Self {
        Self::Invalid
    }
}

pub(super) struct Models<'a> {
    pub(super) meter: super::WireMeter,
    pub keepalive: super::keepalive::Keepalive,
    pub requested: Option<&'a str>,
    pub route: &'a crate::accounts::dispatch::Route,
    pub store: &'a crate::Store,
}

fn response(
    status: StatusCode,
    mut headers: HeaderMap,
    input: mpsc::Receiver<Frame>,
    consumed: watch::Sender<usize>,
) -> Response {
    headers.insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert("no-cache".parse().unwrap());
    headers.insert("x-accel-buffering", "no".parse().unwrap());
    let frames = futures_util::stream::unfold(Some((input, consumed)), |state| async move {
        let (mut rx, consumed) = state?;
        match rx.recv().await {
            Some(frame) => {
                consumed.send_modify(|n| *n = n.wrapping_add(frame.weight));
                Some((Ok(frame.bytes), (!frame.last).then_some((rx, consumed))))
            }
            None => Some((
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete message stream",
                )),
                None,
            )),
        }
    });
    let mut res = Response::new(Body::from_stream(frames));
    *res.status_mut() = status;
    *res.headers_mut() = headers;
    res
}

// A delta reports cumulative counters. Zeroes in subsequent events do not erase
// positive counts supplied in message_start or in an earlier delta.
pub(in crate::personal_keys::gateway) fn merge_usage(
    target: &mut Value,
    patch: &Value,
) -> Result<()> {
    if !target.is_null() && !target.is_object() {
        return Err(upstream());
    }
    for (key, value) in patch.as_object().ok_or_else(upstream)? {
        if key == "cache_creation" && value.is_object() {
            if target[key].is_null() {
                target[key] = serde_json::json!({});
            }
            merge_usage(&mut target[key], value)?;
        } else if value.as_u64() != Some(0) || target.get(key).is_none() {
            target[key] = value.clone();
        }
    }
    Ok(())
}

struct Events<'a> {
    observed: Observation,
    secret_tail: String,
    secret_window: usize,
    message: Value,
    saw_start: bool,
    first_ms: Option<i64>,
    models: Models<'a>,
}
impl Events<'_> {
    fn observe(&mut self, raw: &mut Vec<u8>, started: Instant) -> std::result::Result<bool, Stop> {
        let text = std::str::from_utf8(raw).map_err(|_| upstream())?;
        if (self.models.route.direct_oauth.is_some()
            || self.models.route.is_vertex()
            || self.models.route.is_bedrock())
            && !self.models.route.can_return_error_body(raw)
        {
            return Err(Stop::Invalid);
        }
        let name = text
            .lines()
            .rev()
            .find_map(|line| line.trim().strip_prefix("event:"))
            .unwrap_or("")
            .trim();
        let named_stop = name.eq_ignore_ascii_case("message_stop");
        let mut lines = text
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|s| s.strip_prefix(' ').unwrap_or(s));
        let mut data = Cow::Borrowed(lines.next().unwrap_or(""));
        for next in lines {
            let joined = data.to_mut();
            joined.push('\n');
            joined.push_str(next);
        }
        if name == "error"
            && (!self.models.route.passthrough
                || !self.models.route.can_return_error_body(data.as_bytes()))
        {
            return Err(Stop::Provider(data.into_owned()));
        }
        if data.is_empty() {
            return Ok(named_stop && self.models.route.passthrough);
        }
        if data.trim() == "[DONE]" {
            return Ok(true);
        }
        self.first_ms
            .get_or_insert_with(|| started.elapsed().as_millis() as i64);
        let Ok(mut event) = serde_json::from_str::<Value>(&data) else {
            return Ok(named_stop);
        };
        // Text, thinking, and tool JSON can arrive in several SSE events.
        if self.secret_window > 0 {
            for block in [&event["content_block"], &event["delta"]] {
                for key in ["text", "thinking", "signature", "partial_json"] {
                    if let Some(fragment) = block[key].as_str() {
                        self.secret_tail.push_str(fragment);
                        if self.models.route.echoes_secret(&self.secret_tail) {
                            return Err(Stop::Invalid);
                        }
                        let cut = self.secret_tail.len().saturating_sub(self.secret_window);
                        self.secret_tail
                            .drain(..self.secret_tail.floor_char_boundary(cut));
                    }
                }
            }
        }
        self.observed
            .anthropic(&event, |s| self.models.route.echoes_secret(s));
        self.models.keepalive.observe(&event);
        let ttl = self
            .models
            .route
            .direct_oauth
            .as_ref()
            .and_then(|o| o.usage_ttl);
        match event["type"].as_str() {
            Some("message_start") if !self.saw_start => {
                let msg = &mut event["message"];
                if !msg.is_object() {
                    return Err(Stop::Invalid);
                }
                let mut measured = serde_json::json!({"usage":{}});
                for key in ["type", "role", "model", "usage"] {
                    if let Some(value) = msg.get(key) {
                        measured[key] = value.clone();
                    }
                }
                stream_counters(&measured, self.models.meter)?;
                if !self.models.route.passthrough && !self.models.route.is_bedrock() {
                    // The normal upstream parser reads output tokens from message_delta.
                    if let Some(usage) = measured["usage"].as_object_mut() {
                        usage.remove("output_tokens");
                    }
                }
                self.message = measured;
                self.saw_start = true;
                let m = &self.models;
                let ttl_changed = ttl
                    .is_some_and(|ttl| msg.get_mut("usage").is_some_and(|u| ttl.rewrite(u, false)));
                if !m.route.is_bedrock()
                    && restore_response(msg, m.requested, &m.route.model, m.route.passthrough)
                    || ttl_changed
                {
                    *raw = format!("event: message_start\ndata: {}\n\n", event).into_bytes();
                }
            }
            Some("message_stop") => {
                if self.models.route.is_bedrock()
                    && let Some(usage) = event.get("usage")
                {
                    merge_usage(&mut self.message["usage"], usage)?;
                    stream_counters(&self.message, self.models.meter)?;
                }
                return Ok(true);
            }
            Some("message_start") => return Err(Stop::Invalid),
            Some("message_delta") => {
                let msg = &mut self.message;
                if let Some(usage) = event.get("usage") {
                    merge_usage(&mut msg["usage"], usage)?;
                    stream_counters(msg, self.models.meter)?;
                }
                if ttl.is_some_and(|ttl| {
                    event
                        .get_mut("usage")
                        .is_some_and(|u| ttl.rewrite(u, false))
                }) {
                    *raw = format!("event: message_delta\ndata: {}\n\n", event).into_bytes();
                }
            }
            _ if self.models.route.passthrough => {
                observe_extension_cache(&mut self.message, &event, self.models.meter)?;
            }
            _ => {}
        }
        Ok(named_stop)
    }
}

fn observe_extension_cache(
    message: &mut Value,
    event: &Value,
    meter: super::WireMeter,
) -> Result<()> {
    let usage = &mut message["usage"];
    for key in ["ephemeral_5m_input_tokens", "ephemeral_1h_input_tokens"] {
        if let Some(value) = event["usage"]["cache_creation"][key]
            .as_u64()
            .filter(|n| *n > 0)
        {
            usage["cache_creation"][key] = value.into();
        }
    }
    if usage["cache_read_input_tokens"].as_u64().unwrap_or(0) == 0
        && usage["cached_tokens"].as_u64().unwrap_or(0) == 0
        && let Some(cached) = [&event["message"]["usage"], &event["usage"]]
            .into_iter()
            .find_map(|u| u["cached_tokens"].as_u64().filter(|n| *n > 0))
    {
        usage["cached_tokens"] = cached.into();
    }
    stream_counters(message, meter)?;
    Ok(())
}

pub(super) async fn read<'a>(
    resp: &mut reqwest::Response,
    headers: HeaderMap,
    head: &'a mut Option<oneshot::Sender<Response>>,
    models: Models<'_>,
    started: Instant,
    timing: crate::gemini_config::StreamTiming,
) -> Result<Completed<'a>> {
    let limits = models.store.8.sse_limits;
    let mut output = Output::new(resp.status(), headers, head, limits.queue());
    let mut events = Events {
        observed: Observation::default(),
        secret_tail: String::new(),
        secret_window: models.route.oauth_secret_window(),
        message: serde_json::json!({"usage":{}}),
        saw_start: false,
        first_ms: None,
        models,
    };
    let result = receive(resp, &mut output, &mut events, started, timing).await;
    let eligible_partial = matches!(
        result,
        Err(Stop::MissingTerminal | Stop::Timeout | Stop::Read(_) | Stop::Oversized)
    );
    let error = match result {
        Ok(()) => None,
        Err(Stop::Provider(raw)) => Some(
            super::super::error_events::Provider::stream_error(
                events.models.store,
                events.models.route,
                resp.headers(),
                output.started(),
                raw.as_bytes(),
            )
            .await
            .unwrap_or_else(|_| generic_failure()),
        ),
        other => {
            // The normal forwarder emits a protocol-specific error before the handler's
            // terminal SSE fallback. Passthrough leaves provider frames untouched.
            if output.connected() && !events.models.route.passthrough {
                let reason = match other {
                    Err(Stop::Timeout) => {
                        let seconds = timing.stream_data_interval_timeout;
                        let duration = if seconds >= 60 {
                            format!("{}m{}s", seconds / 60, seconds % 60)
                        } else {
                            format!("{seconds}s")
                        };
                        Some((
                            "stream_timeout",
                            format!("upstream stream idle for {duration}"),
                        ))
                    }
                    Err(Stop::Read(reason)) if output.started() => Some((
                        "stream_read_error",
                        format!("upstream stream disconnected: {reason}"),
                    )),
                    Err(Stop::Oversized) => Some((
                        "response_too_large",
                        format!("upstream SSE line exceeded {} bytes", limits.line()),
                    )),
                    _ => None,
                };
                if let Some((kind, msg)) = reason {
                    let body =
                        serde_json::json!({"type":"error","error":{"type":kind,"message":msg}});
                    output
                        .send(
                            format!("event: error\ndata: {body}\n\n").into_bytes(),
                            false,
                        )
                        .await;
                }
            }
            Some(generic_failure())
        }
    };
    let failure = if let Some(error) = error {
        let observed = eligible_partial
            && stream_counters(&events.message, events.models.meter).is_ok_and(
                |(input, output, cache)| {
                    input + output > 0 || cache.haiku_read > 0 || cache.haiku_create > 0
                },
            );
        if !observed {
            return Err(output.error(error).await);
        }
        Some(error)
    } else {
        None
    };
    Ok(Completed {
        observed: events.observed,
        message: events.message,
        first_ms: events.first_ms,
        output,
        trailer: None,
        failure,
    })
}

async fn receive(
    resp: &mut reqwest::Response,
    output: &mut Output<'_>,
    events: &mut Events<'_>,
    started: Instant,
    timing: crate::gemini_config::StreamTiming,
) -> std::result::Result<(), Stop> {
    let mut frame = EventBuffer::new(events.models.store.8.sse_limits);
    let mut bedrock = events
        .models
        .route
        .is_bedrock()
        .then(super::bedrock::Decoder::default);
    let mut saw_terminal = false;
    let mut last_read = tokio::time::Instant::now();
    let mut last_write = last_read;
    loop {
        let chunk = tokio::select! {
            biased;
            _=wait_since(last_read,timing.stream_data_interval_timeout)=>{
                let m=&events.models;
                if output.connected() && crate::accounts::stream_timeout::observe(m.store,&m.route.account_id,&m.route.credential_tag,&m.route.model).await.is_err() {
                    eprintln!("Failed to persist account stream timeout");
                }
                return Err(Stop::Timeout)
            }
            item=resp.chunk()=>match item {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(_) if saw_terminal => return Ok(()),
                Err(error) => return Err(Stop::Read(transport_reason(&error))),
            },
            _=wait_since(last_write,timing.stream_keepalive_interval),if output.connected()=>{
                if frame.is_empty() || !events.models.route.passthrough {
                    output.send(events.models.keepalive.frame(),false).await;
                }
                last_write=tokio::time::Instant::now();
                continue;
            }
        };
        if let Some(decoder) = &mut bedrock {
            let mut rest = chunk.as_ref();
            while !rest.is_empty() {
                if let Some(mut event) = decoder
                    .next(&mut rest, events.models.store.8.sse_limits)
                    .map_err(Stop::Read)?
                {
                    last_read = tokio::time::Instant::now();
                    saw_terminal |= events.observe(&mut event, started)?;
                    output.send(event, false).await;
                    last_write = tokio::time::Instant::now();
                }
            }
            continue;
        }
        for part in chunk.split_inclusive(|b| *b == b'\n') {
            let complete = match frame.push(part) {
                Ok(complete) => complete,
                Err(()) if saw_terminal => return Ok(()),
                Err(()) => return Err(Stop::Oversized),
            };
            if part.ends_with(b"\n") {
                last_read = tokio::time::Instant::now();
            }
            let Some(mut bytes) = complete else { continue };
            if events.observe(&mut bytes, started)? {
                saw_terminal = true;
            }
            // A disconnected client stops receiving events; continue collecting
            // the provider's final counters for the admitted request.
            output.send(bytes, false).await;
            last_write = tokio::time::Instant::now();
        }
    }
    if bedrock.is_some_and(|decoder| decoder.incomplete()) {
        return Err(Stop::Read("truncated Bedrock frame"));
    }
    let mut frame = match frame.finish() {
        Ok(frame) => frame,
        Err(()) if saw_terminal => return Ok(()),
        Err(()) => return Err(Stop::Oversized),
    };
    if events.models.route.passthrough && !frame.is_empty() {
        saw_terminal |= events.observe(&mut frame, started)?;
        if !frame.ends_with(b"\n") {
            frame.push(b'\n');
        }
        output.send(frame, false).await;
    }
    if saw_terminal {
        Ok(())
    } else {
        Err(Stop::MissingTerminal)
    }
}

pub(super) async fn wait_since(last: tokio::time::Instant, seconds: u64) {
    if seconds == 0 {
        std::future::pending::<()>().await;
    }
    tokio::time::sleep_until(last + Duration::from_secs(seconds)).await;
}
