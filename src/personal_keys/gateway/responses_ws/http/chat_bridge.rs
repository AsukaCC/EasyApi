//! Translate provider Responses events back to the Chat client's protocol.
pub(super) mod cache;
mod request;
pub(super) use request::{body, validate_model};
use serde_json::{Value, json};
use std::collections::HashMap;

fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn now() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
}
fn fallback_id() -> String {
    format!(
        "chatcmpl-{}",
        hex::encode(&uuid::Uuid::new_v4().as_bytes()[..12])
    )
}
fn value_usage(u: &Value) -> Option<Value> {
    u.as_object()?;
    let input = u["input_tokens"]
        .as_u64()
        .or_else(|| u["prompt_tokens"].as_u64())
        .unwrap_or(0);
    let output = u["output_tokens"]
        .as_u64()
        .or_else(|| u["completion_tokens"].as_u64())
        .unwrap_or(0);
    let mut v = json!({"prompt_tokens":input,"completion_tokens":output,"total_tokens":input.checked_add(output)?});
    for (src, dst, fields) in [
        (
            "input_tokens_details",
            "prompt_tokens_details",
            &[
                "cached_tokens",
                "audio_tokens",
                "cache_creation_tokens",
                "cache_write_tokens",
            ][..],
        ),
        (
            "output_tokens_details",
            "completion_tokens_details",
            &[
                "reasoning_tokens",
                "audio_tokens",
                "accepted_prediction_tokens",
                "rejected_prediction_tokens",
            ][..],
        ),
    ] {
        for field in fields {
            if let Some(n) = u[src][*field].as_u64().filter(|n| *n > 0) {
                v[dst][*field] = n.into();
            }
        }
    }
    if v["prompt_tokens_details"]["cache_creation_tokens"].is_null()
        && v["prompt_tokens_details"]["cache_write_tokens"].is_null()
        && let Some(n) = u["cache_creation_input_tokens"].as_u64().filter(|n| *n > 0)
    {
        v["prompt_tokens_details"]["cache_creation_tokens"] = n.into();
    }
    Some(v)
}
// Only terminal evidence can settle the reservation. An earlier positive
// observation without final counters remains available for reconciliation.
pub(super) fn meter(
    usage: &Value,
    saw_usage: bool,
    completed: bool,
    claim: &super::Claim,
    account: &crate::accounts::openai_ws::Account,
    observed: crate::personal_keys::gateway::response_model::Observation,
) -> super::Result<super::paid::Meter> {
    if super::super::codex_adapter::uses_adapter(account)
        && (completed || !usage.is_null())
        && !super::super::codex_adapter::complete_usage(usage)
    {
        return Err(super::upstream());
    }
    let tokens = if usage.is_null() {
        if saw_usage {
            return Err(super::upstream());
        }
        Default::default()
    } else {
        let limits = super::model_limits(account)?;
        super::super::text_usage::parse_chat(
            usage,
            limits,
            claim.max,
            account.platform,
            claim.image_input,
        )
        .ok_or_else(super::upstream)?
    };
    Ok(super::paid::chat_meter(
        tokens,
        &account.model,
        observed,
        completed,
    ))
}

fn finish_reason(v: &Value, tools: bool) -> &'static str {
    match (
        v["status"].as_str(),
        v["incomplete_details"]["reason"].as_str(),
    ) {
        (Some("incomplete"), Some("max_output_tokens")) => "length",
        (Some("incomplete"), Some("content_filter")) => "content_filter",
        (Some("completed"), _) if tools => "tool_calls",
        _ => "stop",
    }
}
pub(super) fn completion(v: &Value, model: &str) -> Value {
    let mut message = json!({"role":"assistant"});
    let mut content = String::new();
    let mut refusal = String::new();
    let mut reasoning = String::new();
    let mut tools = Vec::new();
    for item in array(&v["output"]) {
        match item["type"].as_str() {
            Some("message") => {
                for part in array(&item["content"]) {
                    match part["type"].as_str() {
                        Some("output_text") => content.push_str(string(&part["text"])),
                        Some("refusal") => refusal.push_str(string(&part["refusal"])),
                        _ => (),
                    }
                }
            }
            Some("reasoning") => {
                let text = |key: &str, kind: &str| {
                    array(&item[key])
                        .iter()
                        .filter(|p| p["type"] == kind)
                        .map(|p| string(&p["text"]))
                        .collect::<String>()
                };
                let summary = text("summary", "summary_text");
                if summary.is_empty() {
                    reasoning.push_str(&text("content", "reasoning_text"));
                } else {
                    reasoning.push_str(&summary);
                }
            }
            Some("function_call") => {
                tools.push(json!({
                    "id":item["call_id"],"type":"function",
                    "function":{"name":item["name"],"arguments":item["arguments"]}
                }));
            }
            _ => (),
        }
    }
    for (key, text) in [
        ("content", content),
        ("refusal", refusal),
        ("reasoning_content", reasoning),
    ] {
        if !text.is_empty() {
            message[key] = text.into();
        }
    }
    let reason = finish_reason(v, !tools.is_empty());
    if !tools.is_empty() {
        message["tool_calls"] = tools.into();
    }
    let mut completion = json!({"object":"chat.completion","id":v["id"],"created":now(),"model":model,
        "choices":[{"index":0,"message":message,"finish_reason":reason}]});
    if string(&v["id"]).is_empty() {
        completion["id"] = fallback_id().into();
    }
    if let Some(usage) = value_usage(&v["usage"]) {
        completion["usage"] = usage;
    }
    completion
}

pub(super) struct Chunks {
    id: String,
    model: String,
    created: i64,
    role_sent: bool,
    include_usage: bool,
    tools: HashMap<u64, usize>,
    pub(super) xai: bool,
}
impl Chunks {
    pub(super) fn new(model: &str, include_usage: bool) -> Self {
        Self {
            id: fallback_id(),
            model: model.into(),
            created: now(),
            role_sent: false,
            include_usage,
            xai: false,
            tools: HashMap::new(),
        }
    }
    fn chunk(&self, delta: Value, finish: Option<&str>) -> Value {
        json!({"id":self.id,"model":self.model,"object":"chat.completion.chunk","created":self.created,"choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
    }
    // The caller releases the final frames only after the terminal usage is durable.
    pub(super) fn encode(&mut self, event: &Value, terminal: bool) -> Vec<u8> {
        let kind = string(&event["type"]);
        let part = string(&event["delta"]);
        let index = event["output_index"].as_u64().unwrap_or_default();
        let delta = match kind {
            "response.created" if !self.role_sent => {
                self.role_sent = true;
                if let Some(id) = event["response"]["id"].as_str().filter(|s| !s.is_empty()) {
                    self.id = id.to_owned();
                }
                Some(json!({"role":"assistant"}))
            }
            "response.output_text.delta" if !part.is_empty() => Some(json!({"content":part})),
            "response.refusal.delta" if !part.is_empty() => Some(json!({"refusal":part})),
            "response.reasoning_text.delta" | "response.reasoning_summary_text.delta"
                if !part.is_empty() => Some(json!({"reasoning_content":part})),
            "response.output_item.added" if self.xai && super::grok::server_search_item(&event["item"]) => None,
            "response.output_item.added" if matches!(event["item"]["type"].as_str(), Some("function_call" | "custom_tool_call")) => {
                let idx = self.tools.len();
                self.tools.insert(index, idx);
                Some(json!({"tool_calls":[{
                    "index":idx,"id":event["item"]["call_id"],"type":"function",
                    "function":{"name":event["item"]["name"],"arguments":""}
                }]}))
            }
            "response.function_call_arguments.delta" | "response.custom_tool_call_input.delta"
                if !part.is_empty() => self.tools.get(&index).map(|idx| {
                    json!({"tool_calls":[{"index":idx,"function":{"name":"","arguments":part}}]})
                }),
            _ => None,
        };
        let mut bytes = Vec::new();
        let mut send = |v: Value| {
            bytes.extend_from_slice(b"data: ");
            serde_json::to_writer(&mut bytes, &v).expect("Vec writer");
            bytes.extend_from_slice(b"\n\n");
        };
        if let Some(delta) = delta {
            send(self.chunk(delta, None));
        }
        if terminal {
            let response = &event["response"];
            send(self.chunk(
                json!({}),
                Some(finish_reason(response, !self.tools.is_empty())),
            ));
            if self.include_usage
                && let Some(usage) =
                    value_usage(&response["usage"]).or_else(|| value_usage(&event["usage"]))
            {
                send(
                    json!({"id":self.id,"model":self.model,"created":self.created,"object":"chat.completion.chunk","choices":[],"usage":usage}),
                );
            }
            bytes.extend_from_slice(b"data: [DONE]\n\n");
        }
        bytes
    }
}
