mod cache;
pub(in super::super) use cache::{Seed, previous_seed};
pub(super) mod chat;
pub(super) mod compact;
pub(super) mod composer;
pub(super) mod tools;
use axum::http::{HeaderMap, HeaderValue, header};
use serde_json::{Map, Value};

pub(in super::super) fn compact_history(item: &Value) -> bool {
    matches!(
        item["type"].as_str().map(str::trim),
        Some("compaction" | "compaction_summary")
    )
}

pub(in super::super) use tools::replay::output as tool_output;

pub(in super::super) fn message_images(input: Option<&Value>) -> bool {
    input
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item["type"] == "message")
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .any(|part| {
            matches!(
                part["type"].as_str().map(str::trim),
                Some("input_image" | "image_url")
            )
        })
}

pub(super) fn additional_parameter(name: &str) -> bool {
    matches!(
        name,
        "logprobs"
            | "top_logprobs"
            | "reasoningEffort"
            | "presencePenalty"
            | "frequencyPenalty"
            | "stop"
    )
}

fn level(value: &Value) -> Option<&'static str> {
    match value
        .as_str()?
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
        .as_str()
    {
        "none" => Some("none"),
        "minimal" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" | "xhigh" | "extrahigh" | "max" | "ultra" => Some("high"),
        _ => None,
    }
}

fn normalize_effort(body: &mut Map<String, Value>, model: &str) -> Option<&'static str> {
    let supported = effort_supported(model);
    let mut nested = None;
    if let Some(reasoning) = body.get_mut("reasoning").and_then(Value::as_object_mut) {
        nested = reasoning
            .remove("effort")
            .as_ref()
            .and_then(level)
            .filter(|_| supported);
        if let Some(e) = nested {
            reasoning.insert("effort".into(), e.into());
        }
        if reasoning.is_empty() {
            body.remove("reasoning");
        }
    }
    if matches!(
        model,
        "grok-composer" | "grok-composer-2.5-fast" | "composer-2.5"
    ) {
        body.remove("reasoning");
    }
    let camel = body.remove("reasoningEffort");
    let flat = body
        .remove("reasoning_effort")
        .as_ref()
        .and_then(level)
        .or_else(|| camel.as_ref().and_then(level))
        .filter(|_| supported);
    if let Some(e) = flat {
        body.insert("reasoning_effort".into(), e.into());
    }
    nested.or(flat)
}

use crate::accounts::model_names::grok_efforts as effort_supported;

fn remove_external_web_access(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.remove("external_web_access");
            map.values_mut().for_each(remove_external_web_access);
        }
        Value::Array(items) => items.iter_mut().for_each(remove_external_web_access),
        _ => (),
    }
}

pub(super) fn prepare(
    wire: &mut Value,
    src: &Map<String, Value>,
    headers: &HeaderMap,
    key: &str,
) -> (Option<&'static str>, Option<HeaderValue>) {
    let effort = prepare_fields(wire);
    let body = wire.as_object_mut().expect("Responses body");
    let model = body["model"].as_str().expect("selected model");
    let session = cache::identity(body, src, model, headers, key);
    apply_session(body, session.as_ref());
    (effort, session)
}

// The cache prefix includes promoted tools and the visible text of a compacted turn.
pub(in super::super) fn ws_seed(
    seed: &Map<String, Value>,
    headers: &HeaderMap,
) -> super::Result<Seed> {
    let mut wire = Value::Object(seed.clone());
    let body = wire.as_object_mut().expect("Responses object");
    body.remove("previous_response_id");
    tools::adapt(&mut wire, &mut super::ToolNames::default())?;
    remove_external_web_access(&mut wire);
    let body = wire.as_object().expect("Responses object");
    Ok(Seed::read(body, body, headers))
}

// Use the first client frame throughout a WebSocket, but scope the derived
// UUID to the account-mapped model of this POST and the authenticated caller.
pub(in super::super) fn prepare_ws(
    fields: &mut Map<String, Value>,
    names: &mut super::ToolNames,
    seed: &Seed,
    key_id: &str,
) -> super::Result<Option<&'static str>> {
    let mut wire = Value::Object(std::mem::take(fields));
    tools::adapt(&mut wire, names)?;
    let effort = prepare_fields(&mut wire);
    let body = wire.as_object_mut().expect("Responses object");
    let model = body["model"].as_str().expect("selected model");
    let session = seed.header(key_id, model, model);
    apply_session(body, session.as_ref());
    *fields = std::mem::take(body);
    Ok(effort)
}

pub(super) fn prepare_chat_bridge(
    wire: &mut Value,
    session: Option<&HeaderValue>,
) -> Option<&'static str> {
    let effort = prepare_fields(wire);
    let body = wire.as_object_mut().expect("Responses body");
    body.remove("include");
    body.remove("store");
    apply_session(body, session);
    effort
}

fn apply_session(body: &mut Map<String, Value>, session: Option<&HeaderValue>) {
    body.remove("prompt_cache_key");
    if let Some(session) = session {
        body.insert(
            "prompt_cache_key".into(),
            session.to_str().expect("UUID").into(),
        );
    }
}

fn prepare_fields(wire: &mut Value) -> Option<&'static str> {
    remove_external_web_access(wire);
    let body = wire.as_object_mut().expect("Responses body");
    let model = body["model"]
        .as_str()
        .expect("selected model")
        .to_ascii_lowercase();
    let effort = normalize_effort(body, &model);
    for field in ["prompt_cache_retention", "safety_identifier"] {
        body.remove(field);
    }
    if model == "grok-4.5" {
        for field in [
            "stop",
            "presence_penalty",
            "frequency_penalty",
            "presencePenalty",
            "frequencyPenalty",
        ] {
            body.remove(field);
        }
    }
    if model.starts_with("grok-4.20") {
        body.remove("logprobs");
        body.remove("top_logprobs");
    }
    if let Some(input) = body.get_mut("input") {
        if input.is_object() {
            *input = Value::Array(vec![input.take()]);
        }
        if let Some(items) = input.as_array_mut() {
            for item in items {
                if let Some(map) = item.as_object_mut() {
                    if map.contains_key("role") && !map.contains_key("type") {
                        map.insert("type".into(), "message".into());
                    }
                    if map.get("type").is_some_and(|t| t == "reasoning") {
                        map.remove("status");
                        if map.get("content").is_some_and(Value::is_null) {
                            map.remove("content");
                        }
                    }
                }
            }
        }
    }
    if body
        .get("tools")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty)
    {
        body.remove("tool_choice");
    }
    effort
}

pub(super) fn chat_identity(
    src: &Map<String, Value>,
    model: &str,
    headers: &HeaderMap,
    key: &str,
) -> Option<HeaderValue> {
    cache::identity(src, src, model, headers, key)
}

pub(super) fn bridge_chat(
    src: &Map<String, Value>,
    model: &str,
    session: &Option<HeaderValue>,
) -> bool {
    matches!(model, "grok-4.5" | "grok-4.6" | "grok-4.6-latest")
        && (session.is_some() || super::chat::images(src))
        && chat::eligible(src)
}

pub(super) fn raw_chat(wire: &mut Value, model: &str) -> Option<&'static str> {
    remove_external_web_access(wire);
    let body = wire.as_object_mut().expect("Chat request");
    body.remove("prompt_cache_key");
    let camel = body.remove("reasoningEffort");
    let flat = body.remove("reasoning_effort");
    let effort = flat
        .as_ref()
        .filter(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
        .or(camel.as_ref())
        .and_then(level)
        .filter(|_| effort_supported(model));
    if let Some(effort) = effort {
        body.insert("reasoning_effort".into(), effort.into());
    }
    effort
}

pub(super) fn server_search_item(item: &Value) -> bool {
    item["type"] == "custom_tool_call"
        && item["call_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("xs_") || id.starts_with("as_"))
}

pub(in super::super) fn stream_error_status(event: &Value) -> super::Result<u16> {
    super::stream::failure::Failure::grok_status(event)
}

pub(super) fn requires_usage(
    account: &super::super::Account,
    response_model: Option<&str>,
) -> bool {
    account.platform == "grok"
        || [
            Some(account.model.as_str()),
            account.billing_model.as_deref(),
            response_model,
        ]
        .into_iter()
        .flatten()
        .any(|model| {
            let tail = model
                .rsplit('/')
                .next()
                .unwrap_or(model)
                .trim()
                .to_ascii_lowercase();
            tail == "grok" || tail.starts_with("grok-")
        })
}

pub(super) fn missing_usage() -> super::rejection::Rejection {
    super::rejection::Rejection {
        switch: true,
        same_account: 0,
        error: super::Error::new(
            502,
            "grok_missing_usage",
            "xAI upstream returned a successful chat completion without billable usage",
        )
        .with_upstream_status(502),
    }
}

/// xAI relay keepalives can contain vendor billing data or malformed JSON.
/// An explicit non-ping event type still belongs to the normal Responses meter.
pub(in super::super) fn billing_ping(frame: &str) -> bool {
    let mut lines = frame.lines();
    let Some(event) = lines.next() else {
        return false;
    };
    if event.strip_prefix("event:").map(str::trim) != Some("ping") {
        return false;
    }
    let mut bytes = event.len() + 1;
    let mut data = Vec::new();
    for (i, line) in lines.take_while(|line| !line.is_empty()).enumerate() {
        bytes += line.len() + 1;
        if i >= 15 || bytes > 16 * 1024 {
            return false;
        }
        if let Some(value) = line.strip_prefix("data:") {
            data.push(value.trim_start());
        } else if !line.starts_with(':') {
            return false;
        }
    }
    serde_json::from_str::<Value>(&data.join("\n"))
        .ok()
        .as_ref()
        .and_then(|v| v.get("type"))
        .and_then(Value::as_str)
        .is_none_or(|kind| kind == "ping")
}

pub(in crate::personal_keys::gateway) mod standalone;

pub(in super::super) fn headers(
    client: &HeaderMap,
    account: &super::super::Account,
    raw_stream: Option<bool>,
) -> HeaderMap {
    let mut headers = account.overrides.clone();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers
        .entry(header::ACCEPT)
        .or_insert(HeaderValue::from_static(match raw_stream {
            Some(true) => "text/event-stream",
            Some(false) => "application/json",
            None => "application/json, text/event-stream",
        }));
    if let Some(beta) = client.get("openai-beta") {
        headers.entry("openai-beta").or_insert(beta.clone());
    }
    if let Some(token) = &account.token {
        headers.insert(header::AUTHORIZATION, token.clone());
    }
    headers.remove("x-grok-conv-id");
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_uses_effective_effort_and_tenant_scoped_cache() {
        let make = |model: &str, key: &str| {
            let mut wire = json!({"model":model,"reasoning":{"effort":"x-high"},
                "prompt_cache_key":"synthetic-session","safety_identifier":"private",
                "input":[{"role":"user","content":"hello"}]});
            let src = wire.as_object().unwrap().clone();
            let (effort, session) = prepare(&mut wire, &src, &HeaderMap::new(), key);
            assert_eq!(wire["prompt_cache_key"], session.unwrap().to_str().unwrap());
            assert_ne!(wire["prompt_cache_key"], "synthetic-session");
            assert!(wire.get("safety_identifier").is_none());
            assert_eq!(wire["input"][0]["type"], "message");
            (wire, effort)
        };
        let (a, effort) = make("grok-4.6", "one");
        assert_eq!(a["reasoning"]["effort"], "high");
        assert_eq!(effort, Some("high"));
        assert_eq!(a, make("grok-4.6", "one").0);
        assert_ne!(
            a["prompt_cache_key"],
            make("grok-4.6", "two").0["prompt_cache_key"]
        );
        let (b, effort) = make("grok-4.7", "one");
        assert!(b.get("reasoning").is_none());
        assert_eq!(effort, None);
    }
}
