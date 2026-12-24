use super::*;
use crate::accounts::openai_health::quota;
use chrono::{DateTime, Utc};
use serde_json::Map;
use sha2::{Digest, Sha256};
use std::time::SystemTime;

const LIMIT: usize = 2 << 20;
const NO_ITEM: &str = "Upstream returned 2xx without a compaction output item (native remote compaction v2 unsupported on this chain)";

pub(super) fn payload(model: &str, prompt: &str) -> Value {
    let prompt = prompt.trim();
    json!({"model":model,"instructions":"You are a helpful coding assistant.","stream":true,
        "input":[{"type":"message","role":"user","content":if prompt.is_empty(){"Respond with OK."}else{prompt}},{"type":"compaction_trigger"}]})
}
pub(super) fn headers(id: &str) -> HeaderMap {
    let hash = Sha256::digest(format!("sub2api:codex-compact-probe:v1:{id}"));
    let session = uuid::Builder::from_random_bytes(hash[..16].try_into().expect("16 UUID bytes"))
        .into_uuid()
        .to_string();
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("accept", "text/event-stream"),
        ("content-type", "application/json"),
        ("openai-beta", "responses=experimental"),
        ("x-codex-beta-features", "remote_compaction_v2"),
        ("originator", "codex_exec"),
        ("version", "0.157.1"),
        (
            "user-agent",
            "codex_exec/0.157.1 (Windows 10.0.26200; x86_64) dumb (codex_exec; 0.157.1)",
        ),
        ("session_id", &session),
        ("conversation_id", &session),
        ("x-codex-window-id", &uuid::Uuid::now_v7().to_string()),
    ] {
        headers.insert(name, value.parse().expect("static header or UUID"));
    }
    headers
}
fn item(v: &Value) -> bool {
    matches!(
        v["type"].as_str().map(str::trim),
        Some("compaction" | "compaction_summary")
    )
}
fn has_output(v: &Value) -> bool {
    v["output"].as_array().is_some_and(|a| a.iter().any(item))
}
fn found(raw: &[u8], json: &Value) -> bool {
    if has_output(json) {
        return true;
    }
    let mut matched = false;
    if let Ok(s) = std::str::from_utf8(raw) {
        crate::responses_sse::events(s, |v| {
            matched |= match v["type"].as_str().map(str::trim) {
                Some("response.output_item.done" | "response.output_item.added") => {
                    item(&v["item"])
                }
                Some("response.completed" | "response.done") => has_output(&v["response"]),
                _ => false,
            }
        });
    }
    matched
}

pub(super) struct Observation {
    pub status: Option<u16>,
    pub supported: Option<bool>,
    pub message: String,
    pub windows: Map<String, Value>,
    pub reset: Option<i64>,
    pub plan: Option<String>,
}
impl Observation {
    pub fn unavailable(message: &str) -> Self {
        Self {
            status: None,
            supported: None,
            message: message.into(),
            windows: Map::new(),
            reset: None,
            plan: None,
        }
    }
    pub fn rejected(status: u16) -> Self {
        Self {
            status: Some(status),
            ..Self::unavailable(&format!("API returned {status}"))
        }
    }
    pub fn completed() -> Self {
        Self {
            status: Some(200),
            ..Self::unavailable("")
        }
    }
    pub fn success(&self) -> bool {
        self.status == Some(200) && self.supported == Some(true)
    }
    pub fn stored_error(&self) -> &str {
        match (self.status, self.supported) {
            (Some(200..300), Some(true)) => "",
            (Some(200..300), Some(false)) => {
                "upstream returned 2xx without a compaction output item (native remote compaction v2 unsupported)"
            }
            _ => &self.message,
        }
    }
    pub async fn read(
        mut res: reqwest::Response,
        meter: &mut crate::system_tests::Meter,
        echoes_secret: &(impl Fn(&str) -> bool + Sync),
    ) -> Self {
        let mut bytes = Vec::new();
        let complete = loop {
            match res.chunk().await {
                Ok(None) => break true,
                Ok(Some(chunk)) => {
                    let remaining = LIMIT - bytes.len();
                    bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                    if chunk.len() > remaining {
                        break false;
                    }
                }
                Err(_) => break false,
            }
        };
        if res.status().is_success()
            && let Ok(body) = serde_json::from_slice(&bytes)
        {
            meter.observe(&body, |model| !echoes_secret(model));
        }
        Self::classify(res.status().as_u16(), res.headers(), &bytes, complete)
    }
    fn classify(status: u16, headers: &HeaderMap, raw: &[u8], complete: bool) -> Self {
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
        let (windows, header_reset) = quota::codex(headers, now);
        let body = serde_json::from_slice::<Value>(raw).unwrap_or_default();
        let success = (200..300).contains(&status);
        let supported = if success {
            if found(raw, &body) {
                Some(true)
            } else {
                complete.then_some(false)
            }
        } else if matches!(status, 404 | 405 | 501) {
            Some(false)
        } else if matches!(status, 400 | 403 | 422) {
            let text = String::from_utf8_lossy(raw).to_lowercase();
            (text.contains("compact")
                && ["unsupported", "not support", "not available", "disabled"]
                    .iter()
                    .any(|s| text.contains(s)))
            .then_some(false)
        } else {
            None
        };
        let message = match (status, supported) {
            (200, Some(true)) => String::new(),
            (200, Some(false)) => NO_ITEM.into(),
            (200, None) => "Could not read the complete compact probe response".into(),
            _ => format!("API returned {status}"),
        };
        let err = &body["error"];
        let reset = (status == 429)
            .then(|| header_reset.or_else(|| quota::body_reset(err, now)))
            .flatten();
        let plan = (status == 429)
            .then(|| quota::observed_plan(err))
            .flatten()
            .map(str::to_owned);
        Self {
            status: Some(status),
            supported,
            message,
            windows,
            reset,
            plan,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_verdict_distinguishes_denials_from_inconclusive_reads() {
        for (status, raw, complete, expected) in [
            (
                200,
                r#"{"output":[{"type":"compaction_summary"}]}"#,
                true,
                Some(true),
            ),
            (
                200,
                "data: {\"type\":\"response.completed\",\n data: ignored\ndata: \"response\":{\"output\":[{\"type\":\"compaction\"}]}}\n\n",
                true,
                Some(true),
            ),
            (
                200,
                "data: {\"type\":\"response.in_progress\"}\n",
                false,
                None,
            ),
            (
                200,
                r#"{"output":[{"type":"message","content":"compaction"}]}"#,
                true,
                Some(false),
            ),
            (403, "compact unsupported", true, Some(false)),
            (403, "access denied", true, None),
            (404, "", true, Some(false)),
            (503, "compact unsupported", true, None),
            (
                201,
                r#"{"output":[{"type":"compaction"}]}"#,
                true,
                Some(true),
            ),
        ] {
            let result = Observation::classify(status, &HeaderMap::new(), raw.as_bytes(), complete);
            assert_eq!(result.supported, expected);
            assert_eq!(result.success(), status == 200 && expected == Some(true));
        }
    }
}
