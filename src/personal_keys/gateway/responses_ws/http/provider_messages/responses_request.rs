//! Convert Anthropic history directly so signed reasoning and call IDs survive replay.
use super::*;
use chat_request::{blocks, function, image_url, joined, system_parts};

fn message(role: &str, content: Vec<Value>) -> Value {
    json!({"type":"message","role":role,"content":content})
}
fn text(kind: &str, value: &str) -> Value {
    json!({"type":kind,"text":value})
}

pub(in super::super) fn history(body: &Map<String, Value>, start: usize) -> Vec<Value> {
    history_with_arguments(body, start, |block| block["input"].to_string())
}

pub(super) fn history_with_arguments(
    body: &Map<String, Value>,
    start: usize,
    mut arguments: impl FnMut(&Value) -> String,
) -> Vec<Value> {
    let mut items = Vec::new();
    let system = body
        .get("system")
        .into_iter()
        .flat_map(system_parts)
        .map(|s| text("input_text", s))
        .collect::<Vec<_>>();
    if !system.is_empty() {
        items.push(message("developer", system));
    }
    for turn in blocks(&body["messages"]).iter().skip(start) {
        let content = &turn["content"];
        let role = match turn["role"].as_str() {
            Some("assistant") => "assistant",
            Some("system") => "developer",
            _ => "user",
        };
        if let Some(s) = content.as_str() {
            items.push(message(
                role,
                vec![text(
                    if role == "assistant" {
                        "output_text"
                    } else {
                        "input_text"
                    },
                    s,
                )],
            ));
        } else if role == "assistant" {
            for sig in blocks(content)
                .iter()
                .filter(|b| b["type"] == "thinking")
                .filter_map(|b| b["signature"].as_str())
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && !s.starts_with("gAAAA")
                        && !s.starts_with("ccswitch-openai-reasoning-v1:")
                })
            {
                items.push(json!({"type":"reasoning","encrypted_content":sig}));
            }
            let words = joined(content, "text", "\n\n");
            if !words.is_empty() {
                items.push(message(role, vec![text("output_text", &words)]));
            }
            for b in blocks(content).iter().filter(|b| b["type"] == "tool_use") {
                items.push(json!({"type":"function_call","call_id":b["id"],"name":b["name"],"arguments":arguments(b)}));
            }
        } else {
            let mut parts = Vec::new();
            let mut images = Vec::new();
            for b in blocks(content) {
                match b["type"].as_str() {
                    Some("tool_result") => {
                        let c = &b["content"];
                        let result = c
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| joined(c, "text", "\n\n"));
                        items.push(json!({"type":"function_call_output","call_id":b["tool_use_id"],"output":if result.is_empty(){"(empty)"}else{&result}}));
                        images.extend(
                            blocks(c)
                                .iter()
                                .filter_map(image_url)
                                .map(|url| json!({"type":"input_image","image_url":url})),
                        );
                    }
                    Some("image") => parts.extend(
                        image_url(b).map(|url| json!({"type":"input_image","image_url":url})),
                    ),
                    Some("text") if b["text"].as_str().is_some_and(|s| !s.is_empty()) => {
                        parts.push(json!({"type":"input_text","text":b["text"]}))
                    }
                    _ => (),
                }
            }
            parts.extend(images);
            if !parts.is_empty() {
                items.push(message(role, parts));
            }
        }
    }
    items
}

pub(in super::super) fn to_responses(
    account: &Account,
    body: &Map<String, Value>,
    headers: &HeaderMap,
    floor: u64,
) -> Result<Map<String, Value>> {
    let max = messages::validate_payload(
        body,
        headers,
        model_limits(account)?,
        if account.platform == "grok" {
            messages::PayloadPolicy::GrokResponses
        } else {
            messages::PayloadPolicy::Responses
        },
        false,
    )?
    .max(floor);
    let effort = if body
        .get("thinking")
        .is_some_and(|v| v["type"] == "disabled")
    {
        "none"
    } else {
        match body.get("output_config").and_then(|v| v["effort"].as_str()) {
            Some("max") => "xhigh",
            Some(s) if !s.is_empty() => s,
            _ => "medium",
        }
    };
    let mut req = json!({"model":account.model,"input":history(body,0),"max_output_tokens":max,"include":["reasoning.encrypted_content"],
        "stream":true,"store":false,"parallel_tool_calls":true,"text":{"verbosity":"medium"},"reasoning":{"effort":effort}});
    if effort != "none" {
        req["reasoning"]["summary"] = "auto".into();
    }
    if !chat_request::reasoning_model(body["model"].as_str().unwrap_or_default()) {
        for name in ["temperature", "top_p"] {
            if let Some(s) = body.get(name) {
                req[name] = s.clone();
            }
        }
    }
    if headers
        .get_all("anthropic-beta")
        .iter()
        .flat_map(|v| v.as_bytes().split(|b| *b == b','))
        .any(|s| s.trim_ascii() == b"fast-mode-2026-02-01")
    {
        req["service_tier"] = "priority".into();
    }
    let tools: Vec<_> = body
        .get("tools")
        .into_iter()
        .flat_map(blocks)
        .map(|t| {
            if account.platform == "grok"
                && crate::personal_keys::gateway::grok_search::messages_tool(t)
            {
                return json!({"type":"web_search"});
            }
            let mut f = function(t);
            f["type"] = "function".into();
            f
        })
        .collect();
    if !tools.is_empty() {
        req["tools"] = tools.into();
    }
    if let Some(choice) = body.get("tool_choice") {
        req["tool_choice"] = match choice["type"].as_str() {
            Some("auto" | "none") => choice["type"].clone(),
            Some("any") => "required".into(),
            Some("tool") => json!({"type":"function","name":choice["name"]}),
            _ => choice.clone(),
        };
    }
    let Value::Object(fields) = req else {
        unreachable!("Responses request")
    };
    Ok(fields)
}
