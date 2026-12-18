//! Translate each Gemini SSE data line as it arrives. Keep the terminal usage
//! until wallet/plan settlement succeeds, including when the caller disconnected.
use super::super::{
    Result, WireMeter,
    stream::{Completed, Output, wait_since},
    stream_counters,
};
use super::{Input, Native, Route, function_call, upstream};
use axum::response::Response;
use serde_json::{Value, json};
use std::time::Instant;
use tokio::{sync::oneshot, time::Instant as Clock};

#[derive(Clone, Copy, PartialEq)]
enum Block {
    Text,
    Thinking,
    Tool,
}

struct Writer<'a, 'b> {
    output: Output<'a>,
    route: &'b Route,
    model: &'b str,
    started: bool,
    index: u64,
    block: Option<Block>,
    signature: Option<String>,
    used_tool: bool,
    tail: String,
    overlap: usize,
    grounding: super::Grounding,
    last_write: Clock,
    event_limit: usize,
}

fn encode(event: &Value) -> Result<Vec<u8>> {
    let kind = event["type"].as_str().ok_or_else(upstream)?;
    Ok(format!("event: {kind}\ndata: {event}\n\n").into_bytes())
}

impl Writer<'_, '_> {
    async fn send(&mut self, event: Value) -> Result<()> {
        let bytes = encode(&event)?;
        if bytes.len() > self.event_limit || !self.route.can_return_error_body(&bytes) {
            return Err(upstream());
        }
        if self.output.connected() {
            self.output.send(bytes, false).await;
            self.last_write = Clock::now();
        }
        Ok(())
    }

    fn check_text(&mut self, text: &str) -> Result<()> {
        self.tail.push_str(text);
        if self.route.echoes_secret(&self.tail) {
            return Err(upstream());
        }
        let cut = self.tail.len().saturating_sub(self.overlap);
        let cut = self.tail.floor_char_boundary(cut);
        self.tail.drain(..cut);
        Ok(())
    }

    async fn delta(&mut self, delta: Value) -> Result<()> {
        self.send(json!({"type":"content_block_delta","index":self.index,"delta":delta}))
            .await
    }

    async fn close_block(&mut self) -> Result<()> {
        if self.block.take().is_none() {
            return Ok(());
        }
        if let Some(sig) = self.signature.take() {
            self.delta(json!({"type":"signature_delta","signature":sig}))
                .await?;
        }
        self.send(json!({"type":"content_block_stop","index":self.index}))
            .await?;
        self.index = self.index.checked_add(1).ok_or_else(upstream)?;
        Ok(())
    }

    async fn open(&mut self, kind: Block, block: Value) -> Result<()> {
        self.close_block().await?;
        self.send(json!({"type":"content_block_start","index":self.index,"content_block":block}))
            .await?;
        self.block = Some(kind);
        Ok(())
    }

    async fn part(&mut self, part: &Value) -> Result<()> {
        if let Some(call) = part.get("functionCall").filter(|v| !v.is_null()) {
            let mut tool = function_call(part, call)?;
            let args = tool["input"].take();
            tool["input"] = json!({});
            self.open(Block::Tool, tool).await?;
            if call.get("args").is_some_and(|v| !v.is_null()) {
                self.delta(json!({"type":"input_json_delta","partial_json":args.to_string()}))
                    .await?;
            }
            self.used_tool = true;
            return self.close_block().await;
        }
        if part.as_object().is_none_or(|p| {
            p.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "text" | "thought" | "thoughtSignature" | "inlineData"
                )
            })
        }) {
            return Err(upstream());
        }
        let thought = part["thought"] == true;
        let text = part["text"].as_str().unwrap_or("");
        let signature = part["thoughtSignature"].as_str().filter(|s| !s.is_empty());
        if thought || !text.is_empty() {
            let (kind, name, field) = if thought {
                (Block::Thinking, "thinking_delta", "thinking")
            } else {
                (Block::Text, "text_delta", "text")
            };
            if self.block != Some(kind) {
                let block = if thought {
                    json!({"type":"thinking","thinking":"","signature":""})
                } else {
                    json!({"type":"text","text":""})
                };
                self.open(kind, block).await?;
            }
            if !text.is_empty() {
                self.check_text(text)?;
                self.delta(json!({"type":name,(field):text})).await?;
            }
        }
        if let Some(sig) = signature {
            if !thought {
                self.open(
                    Block::Thinking,
                    json!({"type":"thinking","thinking":"","signature":""}),
                )
                .await?;
            }
            self.signature = Some(sig.into());
            if !thought {
                self.close_block().await?;
            }
        }
        if let Some(image) = super::inline_image(part)? {
            self.check_text(&image)?;
            if self.block != Some(Block::Text) {
                self.open(Block::Text, json!({"type":"text","text":""}))
                    .await?;
            }
            self.delta(json!({"type":"text_delta","text":image}))
                .await?;
        }
        Ok(())
    }

    async fn line(
        &mut self,
        line: &[u8],
        native: &mut Native,
        meter: WireMeter,
        start: Instant,
    ) -> Result<bool> {
        let reply = match native.decode(line, self.route, start)? {
            Input::Skip => return Ok(false),
            Input::Done => return Ok(native.finish.is_some() && native.complete_usage),
            Input::Reply(reply) => reply,
        };
        let usage = native.counts();
        stream_counters(&json!({"usage":usage}), meter)?;
        if !self.started {
            let id = native
                .id
                .clone()
                .unwrap_or_else(|| format!("msg_{}", uuid::Uuid::new_v4().simple()));
            let message = json!({
                "type":"message","role":"assistant","id":id,"model":self.model,"content":[],
                "stop_reason":null,"stop_sequence":null,"usage":usage
            });
            self.send(json!({"type":"message_start","message":message}))
                .await?;
            self.started = true;
        }
        for part in reply["candidates"][0]["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            self.part(part).await?;
        }
        self.grounding
            .capture(&reply["candidates"][0]["groundingMetadata"]);
        Ok(false)
    }

    async fn close_content(&mut self) -> Result<()> {
        let text = std::mem::take(&mut self.grounding).text();
        if !text.is_empty() {
            self.check_text(&text)?;
            self.open(Block::Text, json!({"type":"text","text":""}))
                .await?;
            self.delta(json!({"type":"text_delta","text":text})).await?;
        }
        self.close_block().await
    }
}

enum ReadEnd {
    Eof,
    Timeout,
    ReadError,
}

async fn receive(
    resp: &mut reqwest::Response,
    writer: &mut Writer<'_, '_>,
    native: &mut Native,
    meter: WireMeter,
    store: &crate::Store,
    start: Instant,
) -> std::result::Result<ReadEnd, &'static str> {
    let limit = store.8.sse_limits.line().min(store.8.sse_limits.event());
    let timing = store.8.stream_timing;
    let idle = timing.stream_data_interval_timeout;
    let drain = if idle == 0 { 900 } else { idle };
    let mut line = Vec::new();
    let mut last_read = Clock::now();
    let mut disconnected = None;
    loop {
        if !writer.output.connected() {
            disconnected.get_or_insert_with(Clock::now);
        }
        let chunk = tokio::select! {
            biased;
            _ = wait_since(disconnected.unwrap_or(last_read), drain), if disconnected.is_some() => {
                return Ok(ReadEnd::Timeout);
            }
            _ = wait_since(last_read, idle) => return Ok(ReadEnd::Timeout),
            _ = writer.output.closed(), if disconnected.is_none() => {
                disconnected = Some(Clock::now());
                continue;
            }
            next = resp.chunk() => match next {
                Ok(chunk) => chunk,
                Err(_) => return Ok(ReadEnd::ReadError),
            },
            _ = wait_since(writer.last_write, timing.stream_keepalive_interval), if disconnected.is_none() => {
                writer.send(json!({"type":"ping"})).await.map_err(|_| "stream_read_error")?;
                continue;
            }
        };
        let Some(chunk) = chunk else {
            if !line.is_empty() {
                writer
                    .line(&line, native, meter, start)
                    .await
                    .map_err(|_| "stream_read_error")?;
            }
            return Ok(ReadEnd::Eof);
        };
        for segment in chunk.split_inclusive(|&b| b == b'\n') {
            let bytes = segment.strip_suffix(b"\n").unwrap_or(segment);
            if bytes.len() > limit.saturating_sub(line.len()) {
                return Err("response_too_large");
            }
            line.extend_from_slice(bytes);
            if segment.ends_with(b"\n") {
                last_read = Clock::now();
                if writer
                    .line(&line, native, meter, start)
                    .await
                    .map_err(|_| "stream_read_error")?
                {
                    return Ok(ReadEnd::Eof);
                }
                line.clear();
            }
        }
    }
}

pub(in crate::personal_keys::gateway::messages) async fn stream<'a>(
    resp: &mut reqwest::Response,
    head: &'a mut Option<oneshot::Sender<Response>>,
    route: &Route,
    public_model: &str,
    meter: WireMeter,
    store: &crate::Store,
    start: Instant,
) -> Result<Completed<'a>> {
    let limits = store.8.sse_limits;
    let mut writer = Writer {
        output: Output::new(resp.status(), Default::default(), head, limits.queue()),
        model: public_model,
        route,
        started: false,
        index: 0,
        block: None,
        signature: None,
        used_tool: false,
        tail: String::new(),
        overlap: route.oauth_secret_window(),
        grounding: Default::default(),
        last_write: Clock::now(),
        event_limit: limits.event(),
    };
    let mut native = Native::default();
    let end = receive(resp, &mut writer, &mut native, meter, store, start).await;
    if matches!(end, Ok(ReadEnd::Eof))
        && !writer.started
        && !writer.output.started()
        && writer.output.connected()
    {
        return Err(super::super::Error::empty_antigravity_stream());
    }
    let reason = match end {
        Ok(ReadEnd::Eof) => None,
        Ok(ReadEnd::Timeout) => Some("stream_timeout"),
        Ok(ReadEnd::ReadError) => Some("stream_read_error"),
        Err(reason) => return Err(writer.output.translated_error(upstream(), reason).await),
    };
    // The pinned forwarder retains measured usage on disconnect. When a connected
    // exchange breaks, leave the ambiguous receipt for reconciliation.
    if !writer.started || !native.complete_usage || reason.is_some() && writer.output.connected() {
        return Err(writer
            .output
            .translated_error(upstream(), reason.unwrap_or("stream_read_error"))
            .await);
    }

    let counts = native.counts();
    let message = json!({"type":"message","role":"assistant","model":route.model,"usage":counts});
    let mut trailer = Vec::new();
    if writer.output.connected() {
        if let Err(error) = writer.close_content().await {
            return Err(writer
                .output
                .translated_error(error, "stream_read_error")
                .await);
        }
        let stop = native.stop(writer.used_tool);
        for event in [
            json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":counts}),
            json!({"type":"message_stop"}),
        ] {
            let frame = encode(&event)?;
            if frame.len() > limits.event() || !route.can_return_error_body(&frame) {
                return Err(writer
                    .output
                    .translated_error(upstream(), "stream_read_error")
                    .await);
            }
            trailer.extend(frame);
        }
    }
    Ok(Completed::translated(
        writer.output,
        message,
        native.observed.model,
        native.observed.first_ms,
        trailer,
    ))
}
