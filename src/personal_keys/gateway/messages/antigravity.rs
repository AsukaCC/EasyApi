//! Anthropic Messages on the project-scoped Antigravity OAuth endpoint.
use super::{Result, upstream};
use crate::accounts::dispatch::{Route, gemini::count::Usage};
use serde_json::{Value, json};

mod credits;
pub(super) use credits::dispatch;
mod request;
mod streaming;
pub(in crate::personal_keys::gateway) use request::mode;
pub(super) use request::{output_limit, request, supports_tool, tool_attachment};
pub(super) use streaming::stream;

#[derive(Default)]
pub(super) struct Observed {
    pub model: super::super::response_model::Observation,
    pub first_ms: Option<i64>,
}

fn function_call(part: &Value, call: &Value) -> Result<Value> {
    let name = call["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(upstream)?;
    let args = match call.get("args") {
        None | Some(Value::Null) => json!({}),
        Some(value) if value.is_object() => value.clone(),
        _ => return Err(upstream()),
    };
    let id = match call.get("id") {
        Some(Value::String(id)) if !id.is_empty() => id.clone(),
        None | Some(Value::Null) | Some(Value::String(_)) => {
            format!("{name}-{}", uuid::Uuid::new_v4().simple())
        }
        _ => return Err(upstream()),
    };
    let mut tool = json!({"type":"tool_use","id":id,"name":name,"input":args});
    if let Some(signature) = part["thoughtSignature"].as_str().filter(|s| !s.is_empty()) {
        tool["signature"] = signature.into();
    }
    Ok(tool)
}

// Only embed provider image data. Neither MIME parameters nor arbitrary Markdown
// may escape the inline data URL. The caller separately budgets the encoded frame.
fn inline_image(part: &Value) -> Result<Option<String>> {
    let Some(image) = part.get("inlineData").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let data = image["data"].as_str().ok_or_else(upstream)?;
    if data.is_empty() {
        return Ok(None);
    }
    let mime = image["mimeType"].as_str().ok_or_else(upstream)?;
    let subtype = mime.strip_prefix("image/").ok_or_else(upstream)?;
    if subtype.is_empty()
        || !subtype
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'+'))
        || !data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return Err(upstream());
    }
    Ok(Some(format!("![image](data:{mime};base64,{data})")))
}

enum Input {
    Skip,
    Done,
    Reply(Value),
}

#[derive(Default)]
struct Native {
    observed: Observed,
    id: Option<String>,
    finish: Option<String>,
    usage: Option<Usage>,
    complete_usage: bool,
}

impl Native {
    fn observe_usage(&mut self, metadata: &Value) -> Result<()> {
        if !Usage::has_counters(metadata) {
            return Ok(());
        }
        let usage = Usage::from_metadata(metadata).map_err(|_| upstream())?;
        self.complete_usage = !metadata["candidatesTokenCount"].is_null()
            || !metadata["thoughtsTokenCount"].is_null()
            || !metadata["cachedContentTokenCount"].is_null()
                && metadata["promptTokenCount"].is_null()
            || !metadata["promptTokenCount"].is_null()
                && metadata["totalTokenCount"] == metadata["promptTokenCount"]
            || usage.image_output > 0;
        self.usage = Some(usage);
        Ok(())
    }
    fn decode(&mut self, line: &[u8], route: &Route, start: std::time::Instant) -> Result<Input> {
        if line
            .strip_prefix(b"event:")
            .is_some_and(|event| event.trim_ascii() == b"error")
        {
            return Err(upstream());
        }
        let Some(data) = line.strip_prefix(b"data:").map(<[u8]>::trim_ascii) else {
            return Ok(Input::Skip);
        };
        if data == b"[DONE]" {
            return Ok(Input::Done);
        }
        if data.is_empty() {
            return Ok(Input::Skip);
        }
        if !route.can_return_error_body(data) {
            return Err(upstream());
        }
        let mut frame: Value = serde_json::from_slice(data).map_err(|_| upstream())?;
        self.observed
            .model
            .gemini(&frame, |s| route.echoes_secret(s));
        let reply = frame.get("response").unwrap_or(&frame);
        if frame.get("error").is_some_and(|v| !v.is_null())
            || reply.get("error").is_some_and(|v| !v.is_null())
        {
            return Err(upstream());
        }
        if let Some(id) = reply["responseId"]
            .as_str()
            .or_else(|| frame["responseId"].as_str())
            .filter(|id| !id.is_empty())
        {
            self.id = Some(id.to_string());
        }
        self.observe_usage(&reply["usageMetadata"])?;
        let candidate = &reply["candidates"][0];
        if self.observed.first_ms.is_none()
            && (candidate["content"]["parts"]
                .as_array()
                .is_some_and(|p| !p.is_empty())
                || candidate["finishReason"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()))
        {
            self.observed.first_ms = i64::try_from(start.elapsed().as_millis()).ok();
        }
        if let Some(reason) = candidate["finishReason"].as_str().filter(|s| !s.is_empty()) {
            if reason == "MALFORMED_FUNCTION_CALL" {
                return Err(upstream());
            }
            self.finish = Some(reason.into());
        }

        let reply = frame.get_mut("response").map(Value::take).unwrap_or(frame);
        if !reply.is_object() {
            return Err(upstream());
        }
        Ok(Input::Reply(reply))
    }

    fn counts(&self) -> Value {
        let counts = self.usage.as_ref();
        let mut value = json!({
            "input_tokens":counts.map_or(0,|u|u.input),
            "output_tokens":counts.map_or(0,|u|u.output),
        });
        if let Some(usage) = counts.filter(|u| u.cached != 0) {
            value["cache_read_input_tokens"] = usage.cached.into();
        }
        if let Some(u) = counts.filter(|u| u.image_output > 0) {
            value["image_output_tokens"] = u.image_output.into();
        }
        value
    }

    fn stop(&self, has_tool: bool) -> &'static str {
        if has_tool {
            "tool_use"
        } else if self.finish.as_deref() == Some("MAX_TOKENS") {
            "max_tokens"
        } else {
            "end_turn"
        }
    }
}

// The streaming upstream can send queries and sources on different lines.
// Retain only the first nonempty list of each, bounded by the input line limit.
#[derive(Default)]
struct Grounding {
    queries: String,
    sources: String,
    saw_chunks: bool,
}

impl Grounding {
    fn capture(&mut self, metadata: &Value) {
        if self.queries.is_empty()
            && let Some(queries) = metadata["webSearchQueries"]
                .as_array()
                .filter(|q| !q.is_empty())
        {
            self.queries.push_str("\n\n---\nWeb search queries: ");
            for (i, query) in queries.iter().enumerate() {
                if i > 0 {
                    self.queries.push_str(", ");
                }
                self.queries.push_str(query.as_str().unwrap_or_default());
            }
        }
        if self.saw_chunks {
            return;
        }
        if let Some(chunks) = metadata["groundingChunks"]
            .as_array()
            .filter(|c| !c.is_empty())
        {
            self.saw_chunks = true;
            for (i, web) in chunks
                .iter()
                .enumerate()
                .filter_map(|(i, c)| Some((i, c["web"].as_object()?)))
            {
                let field = |key: &str| {
                    web.get(key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                };
                if self.sources.is_empty() {
                    self.sources.push_str("\n\nSources:");
                }
                use std::fmt::Write;
                let _ = write!(
                    self.sources,
                    "\n[{}] [{}]({})",
                    i + 1,
                    field("title").unwrap_or("Source"),
                    field("uri").unwrap_or("#")
                );
            }
        }
    }

    fn text(mut self) -> String {
        self.queries.push_str(&self.sources);
        self.queries
    }
}

#[derive(Default)]
struct Collected {
    content: Vec<Value>,
    grounding: Grounding,
    native: Native,
    text: String,
    thought: Option<bool>,
    signature: Option<String>,
    size: usize,
    has_tool: bool,
}

impl Collected {
    fn flush(&mut self) {
        let Some(thought) = self.thought.take() else {
            return;
        };
        let text = std::mem::take(&mut self.text);
        if thought {
            let mut part = json!({"type":"thinking","thinking":text});
            if let Some(signature) = self.signature.take() {
                part["signature"] = signature.into();
            }
            self.content.push(part);
        } else if !text.is_empty() {
            self.content.push(json!({"type":"text","text":text}));
        }
    }

    fn reserve(&mut self, bytes: usize, limit: usize) -> Result<()> {
        self.size = self
            .size
            .checked_add(bytes)
            .filter(|size| *size <= limit)
            .ok_or_else(upstream)?;
        Ok(())
    }

    fn line(
        &mut self,
        line: &[u8],
        route: &Route,
        limit: usize,
        start: std::time::Instant,
    ) -> Result<bool> {
        let reply = match self.native.decode(line, route, start)? {
            Input::Done => return Ok(self.native.finish.is_some() && self.native.complete_usage),
            Input::Skip => return Ok(false),
            Input::Reply(reply) => reply,
        };
        let candidate = &reply["candidates"][0];
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(call) = part.get("functionCall").filter(|v| !v.is_null()) {
                let tool = function_call(part, call)?;
                self.reserve(serde_json::to_vec(&tool)?.len().saturating_add(1), limit)?;
                self.flush();
                self.has_tool = true;
                self.content.push(tool);
                continue;
            }
            // Meter the retained content and per-block allocations before appending.
            let text = part["text"].as_str().unwrap_or("");
            let signature = part["thoughtSignature"].as_str();
            let thought = part["thought"] == true;
            if part.as_object().is_none_or(|p| {
                p.keys().any(|k| {
                    !matches!(
                        k.as_str(),
                        "text" | "thought" | "thoughtSignature" | "inlineData"
                    )
                })
            }) {
                return Err(upstream());
            }
            let boundary = self.thought != Some(thought);
            let size = text
                .len()
                .saturating_add(signature.map_or(0, str::len))
                .saturating_add(if boundary || signature.is_some() {
                    64
                } else {
                    0
                });
            self.reserve(size, limit)?;
            if boundary {
                self.flush();
            }
            self.thought = Some(thought);
            self.text.push_str(text);
            if let Some(sig) = signature {
                if !thought {
                    self.flush();
                    self.thought = Some(true);
                }
                self.signature = Some(sig.into());
                self.flush();
            }
            if let Some(image) = inline_image(part)? {
                self.reserve(image.len().saturating_add(64), limit)?;
                if self.thought == Some(true) {
                    self.flush();
                }
                self.thought = Some(false);
                self.text.push_str(&image);
                self.flush();
            }
        }
        self.grounding
            .capture(&reply["candidates"][0]["groundingMetadata"]);
        Ok(false)
    }

    fn finish(mut self, route: &Route, limit: usize) -> Result<(Value, Observed)> {
        self.flush();
        let grounding = std::mem::take(&mut self.grounding).text();
        if !grounding.is_empty() {
            self.reserve(grounding.len().saturating_add(64), limit)?;
            self.content.push(json!({"type":"text","text":grounding}));
        }
        if self.native.observed.first_ms.is_none() && self.native.usage.is_none() {
            return Err(super::Error::empty_antigravity_stream());
        }
        if self.native.finish.is_none() || !self.native.complete_usage {
            return Err(upstream());
        }
        let stop = self.native.stop(self.has_tool);
        let usage = self.native.counts();
        let message = json!({
            "type":"message", "role":"assistant",
            "id":self.native.id.unwrap_or_else(||format!("msg_{}",uuid::Uuid::new_v4().simple())),
            "model":route.model, "content":self.content, "stop_reason":stop,
            "usage":usage
        });
        let bytes = serde_json::to_vec(&message)?;
        if bytes.len() > limit || !route.can_return_error_body(&bytes) {
            return Err(upstream());
        }
        Ok((message, self.native.observed))
    }
}

pub(super) async fn response(
    upstream_response: &mut reqwest::Response,
    route: &Route,
    line_limit: usize,
    limit: usize,
    idle_seconds: u64,
    start: std::time::Instant,
) -> Result<(Value, Observed)> {
    let mut last_line = tokio::time::Instant::now();
    let mut collected = Collected::default();
    let mut line = Vec::new();
    loop {
        let reading = upstream_response.chunk();
        let chunk = if idle_seconds == 0 {
            reading.await
        } else {
            tokio::time::timeout_at(
                last_line + std::time::Duration::from_secs(idle_seconds),
                reading,
            )
            .await
            .map_err(|_| upstream())?
        }
        .map_err(|_| upstream())?;
        let Some(chunk) = chunk else { break };
        for segment in chunk.split_inclusive(|&b| b == b'\n') {
            let bytes = segment.strip_suffix(b"\n").unwrap_or(segment);
            if bytes.len() > line_limit.saturating_sub(line.len()) {
                return Err(upstream());
            }
            line.extend_from_slice(bytes);
            if segment.ends_with(b"\n") {
                last_line = tokio::time::Instant::now();
                if collected.line(&line, route, limit, start)? {
                    return collected.finish(route, limit);
                }
                line.clear();
            }
        }
    }
    collected.line(&line, route, limit, start)?;
    collected.finish(route, limit)
}

#[test]
fn antigravity_usage_ignores_empty_frames_and_honors_explicit_zero() {
    let mut native = Native::default();
    assert!(native.observe_usage(&json!({"promptTokenCount":14,"cachedContentTokenCount":9,"candidatesTokenCount":6,"thoughtsTokenCount":2})).is_ok());
    for frame in [
        json!({}),
        Value::Null,
        json!({"totalTokenCount":22,"promptTokenCount":null}),
    ] {
        assert!(native.observe_usage(&frame).is_ok());
    }
    assert_eq!(
        native.counts(),
        json!({"input_tokens":5,"output_tokens":8,"cache_read_input_tokens":9})
    );
    assert!(native.complete_usage);
    assert!(
        native
            .observe_usage(&json!({"cachedContentTokenCount":11}))
            .is_ok()
    );
    assert_eq!(native.counts()["input_tokens"], 0);
    assert!(
        native
            .observe_usage(&json!({"promptTokenCount":0,"candidatesTokenCount":0}))
            .is_ok()
    );
    assert_eq!(native.counts(), json!({"input_tokens":0,"output_tokens":0}));
}
