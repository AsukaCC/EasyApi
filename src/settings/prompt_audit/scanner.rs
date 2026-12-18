use super::config::{Endpoint, SCANNERS, category};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Verdict {
    Pass,
    Flag,
    Block,
}
#[derive(Clone, Copy)]
pub(super) struct Failure {
    pub code: &'static str,
    pub http: u16,
    pub retryable: bool,
    pub timeout: bool,
}
impl Failure {
    pub fn unavailable(http: u16, retryable: bool) -> Self {
        Self {
            code: "prompt_guard_unavailable",
            http,
            retryable,
            timeout: false,
        }
    }
    pub(super) fn invalid() -> Self {
        Self {
            code: "prompt_guard_invalid_response",
            http: 0,
            retryable: false,
            timeout: false,
        }
    }
}
pub(super) enum ReadError {
    TooLarge,
    Transport(bool),
}
pub(super) async fn bounded(mut response: reqwest::Response) -> Result<Vec<u8>, ReadError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| ReadError::Transport(e.is_timeout()))?
    {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err(ReadError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
pub(super) fn auth(request: reqwest::RequestBuilder, token: &str) -> reqwest::RequestBuilder {
    if token.is_empty() {
        request
    } else {
        request.bearer_auth(token)
    }
}
pub(super) async fn scan(
    client: &reqwest::Client,
    ep: &Endpoint,
    token: &str,
    text: &str,
    scanners: &[String],
) -> Result<Outcome, Failure> {
    let payload = json!({"model":ep.model,"messages":[{"role":"user","content":text}],"temperature":0,"max_tokens":64,"seed":42});
    let response = auth(
        client.post(format!("{}/v1/chat/completions", ep.base_url)),
        token,
    )
    .timeout(std::time::Duration::from_millis(ep.timeout_ms as u64))
    .header(reqwest::header::CONTENT_TYPE, "application/json")
    .body(payload.to_string())
    .send()
    .await
    .map_err(|e| Failure {
        timeout: e.is_timeout(),
        ..Failure::unavailable(0, true)
    })?;
    let http = response.status();
    if !http.is_success() {
        return Err(Failure::unavailable(
            http.as_u16(),
            http.as_u16() == 429 || http.is_server_error(),
        ));
    }
    let bytes = bounded(response).await.map_err(|e| match e {
        ReadError::TooLarge => Failure::invalid(),
        ReadError::Transport(timeout) => Failure {
            timeout,
            ..Failure::unavailable(0, true)
        },
    })?;
    classification(&bytes, scanners, ep).ok_or_else(Failure::invalid)
}
fn classification(bytes: &[u8], scanners: &[String], ep: &Endpoint) -> Option<Outcome> {
    let Ok(doc) = serde_json::from_slice::<Value>(bytes) else {
        return None;
    };
    let content = &doc["choices"][0]["message"]["content"];
    let text = match content {
        Value::String(s) => std::borrow::Cow::Borrowed(s.as_str()),
        Value::Array(items) => std::borrow::Cow::Owned(
            items
                .iter()
                .filter_map(|v| v["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => return None,
    };
    let mut safety = "";
    let mut categories = "";
    for line in text.lines() {
        let Some((name, value)) = line.trim().split_once(':') else {
            continue;
        };
        let slot = if name.eq_ignore_ascii_case("safety") {
            &mut safety
        } else if name.eq_ignore_ascii_case("categories") {
            &mut categories
        } else {
            continue;
        };
        if !slot.is_empty() {
            return None;
        }
        *slot = value.trim();
    }
    if categories.is_empty() {
        return None;
    }
    let mut detected = [false; 9];
    let mut unknown = false;
    let mut scores = [None; 9];
    let mut elevated = false;
    for raw in categories.split(',').map(str::trim) {
        if raw.is_empty() || raw.eq_ignore_ascii_case("none") || raw.eq_ignore_ascii_case("n/a") {
            continue;
        }
        let id = category(raw);
        if let Some(index) = SCANNERS.iter().position(|s| *s == id) {
            detected[index] = true;
            if scanners.contains(&id) {
                scores[index] = Some(if safety.eq_ignore_ascii_case("unsafe") {
                    1.0
                } else if safety.eq_ignore_ascii_case("controversial") {
                    0.5
                } else {
                    0.0
                });
                elevated |= matches!(id.as_str(), "jailbreak" | "pii" | "suicide_and_self_harm");
            }
        } else {
            unknown = true;
        }
    }
    let (verdict, risk) = match safety.to_ascii_lowercase().as_str() {
        "safe" => (Verdict::Pass, "low"),
        "controversial" if elevated => (Verdict::Block, "critical"),
        "unsafe" if scores.iter().any(Option::is_some) || unknown || !detected.contains(&true) => {
            (Verdict::Block, "critical")
        }
        "unsafe" => (Verdict::Flag, "high"),
        "controversial" => (Verdict::Flag, "medium"),
        _ => return None,
    };
    Some(Outcome {
        verdict,
        risk,
        detected,
        scores,
        endpoint: ep.id.clone(),
        model: ep.model.clone(),
    })
}

pub(super) struct Outcome {
    pub verdict: Verdict,
    pub risk: &'static str,
    pub detected: [bool; 9],
    pub scores: [Option<f64>; 9],
    pub endpoint: String,
    pub model: String,
}

impl Outcome {
    pub fn merge(&mut self, other: Self) {
        if other.verdict > self.verdict {
            self.verdict = other.verdict;
            self.risk = other.risk;
            self.endpoint = other.endpoint;
            self.model = other.model;
        }
        for i in 0..SCANNERS.len() {
            self.detected[i] |= other.detected[i];
            if other.scores[i] > self.scores[i] {
                self.scores[i] = other.scores[i];
            }
        }
    }
}
