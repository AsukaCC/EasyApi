//! Keep the latest provider counters outside the request future so cancellation can settle them.
use super::{Failure, Protocol};
use crate::{
    accounts::openai_health::quota, modeltrace, personal_keys::gateway::fingerprint::Meter,
};
use axum::http::HeaderMap;
use serde_json::{Map, Value};
use std::time::Instant;

#[derive(Default)]
pub(in crate::accounts::fingerprint::jobs) struct Health {
    pub windows: Map<String, Value>,
    pub reset: Option<i64>,
    pub unauthorized: bool,
    pub plan: Option<String>,
}
impl Health {
    pub(super) fn headers(&mut self, status: u16, headers: &HeaderMap) {
        let (windows, reset) = quota::codex(headers, super::super::now().timestamp());
        self.windows = windows;
        self.reset = reset.filter(|_| status == 429);
        self.unauthorized = status == 401;
    }
    pub(super) fn body(&mut self, doc: &Value, safe: impl Fn(&str) -> bool) {
        let error = &doc["error"];
        self.plan = quota::observed_plan(error)
            .filter(|plan| plan.len() <= 200 && safe(plan))
            .map(str::to_lowercase);
        if self.reset.is_none() {
            self.reset = quota::body_reset(&doc["error"], super::super::now().timestamp());
        }
    }
    pub(in crate::accounts::fingerprint::jobs) fn changed(&self) -> bool {
        self.unauthorized || self.plan.is_some() || self.reset.is_some() || !self.windows.is_empty()
    }
}

pub(in crate::accounts::fingerprint::jobs) struct Progress {
    pub meter: Meter,
    pub first_ms: Option<i64>,
    pub health: Health,
    start: Instant,
    expected: usize,
    protocol: Protocol,
    reported_input: u64,
    input_includes_cache: bool,
    text: String,
    enough: bool,
}
impl Progress {
    pub fn new(start: Instant, expected: usize, protocol: Protocol) -> Self {
        Self {
            meter: Default::default(),
            first_ms: None,
            health: Default::default(),
            start,
            expected,
            protocol,
            reported_input: 0,
            input_includes_cache: true,
            text: String::new(),
            enough: false,
        }
    }
    pub(super) fn first(&mut self) {
        self.first_ms
            .get_or_insert_with(|| self.start.elapsed().as_millis() as i64);
    }
    pub fn finish(&mut self, result: Result<String, Failure>) -> Result<String, Failure> {
        match result {
            Err(Failure::Upstream | Failure::Timeout) if self.enough => {
                Ok(std::mem::take(&mut self.text))
            }
            result => result,
        }
    }
    pub(super) fn observe(&mut self, doc: &Value, safe: impl Fn(&str) -> bool) {
        let mut reported = doc;
        for name in ["response", "message"] {
            if reported[name].is_object() {
                reported = &reported[name];
            }
        }
        if let Some(model) = reported["model"].as_str().filter(|s| !s.is_empty()) {
            self.meter.model = safe(model).then(|| model.chars().take(200).collect());
        }
        let usage = &reported["usage"];
        let count = |key: &str| usage[key].as_u64();
        if let Some(total) = count("prompt_tokens").or_else(|| count("input_tokens")) {
            self.reported_input = total;
        }
        if let Some(output) = count("completion_tokens").or_else(|| count("output_tokens")) {
            self.meter.output = output;
        }
        for name in ["input_tokens_details", "prompt_tokens_details"] {
            if let Some(read) = usage[name]["cached_tokens"].as_u64() {
                self.meter.read = read.try_into().unwrap_or(u32::MAX);
            }
        }
        // Responses reports a total including cached input. Claude reports fresh input separately.
        if let Some(read) = count("cache_read_input_tokens") {
            self.meter.read = read.try_into().unwrap_or(u32::MAX);
            self.input_includes_cache = false;
        }
        self.meter.input = if self.input_includes_cache {
            self.reported_input.saturating_sub(self.meter.read.into())
        } else {
            self.reported_input
        };
        if let Some(write) = count("cache_creation_input_tokens") {
            self.meter.write = write.try_into().unwrap_or(u32::MAX);
        }
    }
    fn line(&mut self, line: &[u8], safe: &impl Fn(&str) -> bool) -> Result<bool, Failure> {
        let line = String::from_utf8_lossy(line);
        let Some(data) = crate::responses_sse::data(line.trim()) else {
            return Ok(false);
        };
        if data == "[DONE]" {
            return if self.protocol.claude_stream() {
                Ok(true)
            } else {
                Err(Failure::Upstream)
            };
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return Ok(false);
        };
        self.observe(&event, safe);
        let delta = match (self.protocol, event["type"].as_str()) {
            (Protocol::Codex, Some("response.completed" | "response.done"))
            | (Protocol::Vertex | Protocol::ClaudeOAuth, Some("message_stop")) => return Ok(true),
            (_, Some("error")) | (Protocol::Codex, Some("response.failed")) => {
                return Err(Failure::Upstream);
            }
            (Protocol::Codex, Some("response.output_text.delta")) => event["delta"].as_str(),
            (Protocol::Vertex | Protocol::ClaudeOAuth, Some("content_block_delta")) => {
                event["delta"]["text"].as_str()
            }
            _ => None,
        };
        if let Some(delta) = delta.filter(|s| !s.is_empty() && !self.enough) {
            self.first();
            if delta.len() > (16 << 10) - self.text.len() {
                return Err(Failure::Upstream);
            }
            self.text.push_str(delta);
            if !safe(&self.text) {
                return Err(Failure::Fatal);
            }
            if !delta.as_bytes().last().is_some_and(u8::is_ascii_digit) {
                self.enough = modeltrace::parse_numbers(&self.text).len() >= self.expected;
            }
        }
        Ok(false)
    }
    pub(super) async fn read(
        &mut self,
        mut response: reqwest::Response,
        safe: impl Fn(&str) -> bool,
    ) -> Result<String, Failure> {
        let mut pending = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Upstream)? {
            for part in chunk.split_inclusive(|&b| b == b'\n') {
                if part.len() > (2 << 20) - pending.len() {
                    return Err(Failure::Upstream);
                }
                pending.extend_from_slice(part);
                if pending.last() == Some(&b'\n') {
                    if self.line(&pending, &safe)? {
                        return Ok(std::mem::take(&mut self.text));
                    }
                    pending.clear();
                }
            }
        }
        if self.protocol.claude_stream() {
            Ok(std::mem::take(&mut self.text))
        } else {
            Err(Failure::Upstream)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_counters_survive_a_cancelled_sample() {
        let mut progress = Progress::new(Instant::now(), 1, Protocol::Codex);
        let safe = |_: &str| true;
        progress
            .line(
                br#"data: {"type":"response.output_text.delta","delta":"5 "}"#,
                &safe,
            )
            .unwrap();
        assert!(progress.enough);
        progress.observe(&serde_json::json!({"usage":{"input_tokens":9}}), safe);
        for _ in 0..2 {
            progress.observe(
                &serde_json::json!({"usage":{"input_tokens_details":{"cached_tokens":2}}}),
                safe,
            );
        }
        progress.observe(
            &serde_json::json!({"response":{"model":"example","usage":{"output_tokens":3}}}),
            safe,
        );
        assert_eq!(
            (
                progress.meter.input,
                progress.meter.read,
                progress.meter.output
            ),
            (7, 2, 3)
        );
        assert_eq!(progress.meter.model.as_deref(), Some("example"));
        assert_eq!(
            progress.finish(Err(Failure::Cancelled)),
            Err(Failure::Cancelled)
        );
        assert_eq!(progress.finish(Err(Failure::Timeout)).unwrap(), "5 ");
    }

    #[test]
    fn vertex_history_reuses_metadata_and_reads_separate_usage_buckets() {
        let first = Protocol::Vertex
            .payload("claude-sonnet-4-6", "first", "low", None)
            .unwrap()
            .0;
        let (second, max) = Protocol::Vertex
            .payload("claude-sonnet-4-6", "second", "low", first.get("metadata"))
            .unwrap();
        assert_eq!(max, Some(1536));
        assert_eq!(first["metadata"], second["metadata"]);
        assert_eq!(second["messages"][0]["content"], "second");
        assert!(second.get("temperature").is_none() && second.get("model").is_none());
        let mut progress = Progress::new(Instant::now(), 3, Protocol::Vertex);
        let safe = |_: &str| true;
        for line in [
            r#"data: {"type":"message_start","message":{"model":"example","usage":{"input_tokens":2,"cache_read_input_tokens":5}}}"#,
            r#"data: {"type":"content_block_delta","delta":{"text":"1 2 3 "}}"#,
            r#"data: {"type":"message_delta","usage":{"output_tokens":4}}"#,
        ] {
            assert_eq!(progress.line(line.as_bytes(), &safe), Ok(false));
        }
        assert_eq!(progress.line(b"data: [DONE]", &safe), Ok(true));
        assert!(progress.enough);
        assert_eq!(
            (
                progress.meter.input,
                progress.meter.read,
                progress.meter.output
            ),
            (2, 5, 4)
        );
    }

    #[tokio::test]
    async fn native_anthropic_sampling_reads_final_usage_after_the_answer() {
        let model = "claude-sonnet-4-6";
        let (body, max) = Protocol::ClaudeOAuth
            .payload(model, "challenge", "low", None)
            .unwrap();
        assert_eq!(body["model"], model);
        assert_eq!(body["messages"][0]["content"], "challenge");
        assert_eq!(body["stream"], true);
        assert_eq!(body["output_config"]["effort"], "low");
        assert!(body.get("temperature").is_none());
        assert!(body.get("metadata").is_none());
        assert_eq!(max, Some(1536));
        let wire = concat!(
            "data: ",
            r#"{"type":"message_start","message":{"model":"observed","usage":{"input_tokens":7,"cache_read_input_tokens":2,"cache_creation_input_tokens":3}}}"#,
            "\n",
            "data: ",
            r#"{"type":"content_block_delta","delta":{"text":"1 2 3 "}}"#,
            "\n",
            "data: ",
            r#"{"type":"message_delta","usage":{"output_tokens":8}}"#,
            "\n",
            "data: ",
            r#"{"type":"message_stop"}"#,
            "\n",
        );
        let response = axum::http::Response::new(reqwest::Body::from(wire));
        let mut progress = Progress::new(Instant::now(), 3, Protocol::ClaudeOAuth);
        assert_eq!(
            progress.read(response.into(), |_| true).await.unwrap(),
            "1 2 3 "
        );
        assert!(progress.enough && progress.first_ms.is_some());
        let meter = progress.meter;
        assert_eq!(meter.model.as_deref(), Some("observed"));
        assert_eq!(
            (meter.input, meter.read, meter.write, meter.output),
            (7, 2, 3, 8)
        );
    }

    #[test]
    fn credential_echo_across_deltas_discards_sample() {
        let mut progress = Progress::new(Instant::now(), 3, Protocol::Codex);
        let safe = |text: &str| !text.contains("fixture");
        assert_eq!(
            progress.line(
                br#"data: {"type":"response.output_text.delta","delta":"fix"}"#,
                &safe
            ),
            Ok(false)
        );
        assert_eq!(
            progress.line(
                br#"data: {"type":"response.output_text.delta","delta":"ture"}"#,
                &safe
            ),
            Err(Failure::Fatal)
        );
    }
}
