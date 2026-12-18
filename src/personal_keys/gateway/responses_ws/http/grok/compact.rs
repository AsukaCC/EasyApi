use super::super::{Result, invalid, upstream};
use serde_json::{Value, json};

// MIT, Copyright (c) 2026 JiangCheng. Protocol text from EasySub2api
// 385a7400, backend/internal/service/openai_gateway_grok_compact.go.
const PROMPT: &str = include_str!("compact_prompt.txt");

pub(in super::super) fn input(input: Value) -> Result<Value> {
    let mut items = match input {
        Value::Null => Vec::new(),
        Value::Array(items) => items,
        Value::Object(_) => vec![input],
        Value::String(_) => vec![user_text(input)],
        _ => return Err(invalid("compact input must be a string, object, or array")),
    };
    items.push(user_text(PROMPT.into()));
    Ok(Value::Array(items))
}

fn user_text(text: Value) -> Value {
    json!({"type":"message","role":"user","content":[{"type":"input_text","text":text}]})
}

pub(in super::super) fn prepare(wire: &mut Value) -> Result<Option<&'static str>> {
    let effort = super::prepare_fields(wire);
    let body = wire.as_object_mut().expect("Responses body");
    let history = body.remove("input").unwrap_or(Value::Null);
    body.insert("input".into(), input(history)?);
    body.insert("include".into(), json!(["reasoning.encrypted_content"]));
    body.insert("stream".into(), false.into());
    body.insert("store".into(), false.into());
    body.remove("prompt_cache_key");
    if body
        .get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| !tools.is_empty())
    {
        body.insert("tool_choice".into(), "none".into());
    }
    Ok(effort)
}

pub(in super::super) fn convert(response: &mut Value) -> Result<()> {
    let output = response["output"].as_array().ok_or_else(upstream)?;
    let mut encrypted = None;
    let mut summary = Vec::new();
    for item in output {
        match item["type"].as_str().map(str::trim) {
            Some("reasoning") => {
                if let Some(text) = item["encrypted_content"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    encrypted = Some(text);
                }
            }
            Some("message") => summary.extend(
                item["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part["text"].as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
            ),
            _ => (),
        }
    }
    let mut compact = json!({
        "id":format!("cmp_{}", uuid::Uuid::new_v4().simple()), "type":"compaction",
        "status":"completed","encrypted_content":encrypted.ok_or_else(upstream)?
    });
    if !summary.is_empty() {
        compact["summary"] = json!([{"type":"summary_text","text":summary.join("\n")}]);
    }
    response["output"] = json!([compact]);
    response["status"] = "completed".into();
    response
        .as_object_mut()
        .expect("Responses body")
        .remove("output_text");
    Ok(())
}
