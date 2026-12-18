use super::response;
use crate::{Store, settings::rectifier};
use serde_json::{Map, Value, json};

pub(in crate::personal_keys::gateway) async fn applies(
    store: &Store,
    model: &str,
    body: &[u8],
) -> bool {
    let model = model.to_ascii_lowercase();
    if !["claude-", "opus-", "sonnet-", "haiku-"]
        .iter()
        .any(|prefix| model.starts_with(prefix))
    {
        return false;
    }
    let policy = {
        let Ok(mut db) = store.0.acquire().await else {
            return false;
        };
        let Ok(policy) = rectifier::load(&mut db).await else {
            return false;
        };
        policy
    };
    if !(policy.enabled && policy.apikey_signature_enabled) {
        return false;
    }
    let message = response::upstream_message(body)
        .unwrap_or_default()
        .to_lowercase();
    signature_error(&message, body, &policy.apikey_signature_patterns)
}

fn signature_error(message: &str, body: &[u8], patterns: &[String]) -> bool {
    if message.contains("signature")
        || message.contains("thinking")
            && (message.contains("expected") || message.contains("cannot be modified"))
        || [
            "empty content",
            "content blocks must be non-empty",
            "thinking block must contain",
        ]
        .iter()
        .any(|p| message.contains(p))
    {
        return true;
    }
    let raw = String::from_utf8_lossy(body).to_lowercase();
    patterns
        .iter()
        .map(|s| s.trim())
        .any(|s| !s.is_empty() && raw.contains(&s.to_lowercase()))
}

pub(in crate::personal_keys::gateway) async fn budget(
    store: &Store,
    body: &[u8],
    payload: &mut Map<String, Value>,
    max: u64,
) -> Option<u64> {
    let message = response::upstream_message(body)?.to_lowercase();
    let baseten = message.contains("baseten reasoning is enabled")
        && message.contains("must be greater than 1024 to reserve tokens for a final answer");
    let minimum = message.contains("thinking")
        && (message.contains("budget_tokens") || message.contains("budget tokens"))
        && (message.contains(">= 1024")
            || message.contains("greater than or equal to 1024")
            || message.contains("1024") && message.contains("input should be"));
    if !baseten && !minimum {
        return None;
    }
    if payload
        .get("thinking")
        .is_some_and(|t| t["type"] == "adaptive")
    {
        return None;
    }
    let mut db = store.0.acquire().await.ok()?;
    let enabled = rectifier::load(&mut db)
        .await
        .map_or(true, |p| p.enabled && p.thinking_budget_enabled);
    if !enabled {
        return None;
    }
    let thinking = payload.entry("thinking").or_insert_with(|| json!({}));
    let new_max = if max < 32001 { 64000 } else { max };
    if new_max == max && thinking["type"] == "enabled" && thinking["budget_tokens"] == 32000 {
        return None;
    }
    thinking["type"] = json!("enabled");
    thinking["budget_tokens"] = json!(32000);
    payload.insert("max_tokens".into(), json!(new_max));
    Some(new_max)
}

pub(in crate::personal_keys::gateway) async fn tool_signature(store: &Store, body: &[u8]) -> bool {
    let message = response::upstream_message(body)
        .unwrap_or_default()
        .to_lowercase();
    if ![
        "tool_use",
        "tool_result",
        "functioncall",
        "function_call",
        "functionresponse",
        "function_response",
    ]
    .iter()
    .any(|s| message.contains(s))
    {
        return false;
    }
    if signature_error(&message, body, &[]) {
        return true;
    }
    let Ok(mut db) = store.0.acquire().await else {
        return false;
    };
    rectifier::load(&mut db)
        .await
        .is_ok_and(|policy| signature_error(&message, body, &policy.apikey_signature_patterns))
}

fn json_text(value: &Value) -> String {
    // Match the escaping of Go's encoding/json for embedded JSON text.
    value
        .to_string()
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
fn tool_text(block: &Value) -> Option<String> {
    let mut text = String::new();
    match block["type"].as_str()? {
        "tool_use" => {
            text.push_str("(tool_use)");
            for key in ["name", "id"] {
                if let Some(v) = block[key].as_str().filter(|s| !s.is_empty()) {
                    text.push_str(&format!(" {key}={v}"));
                }
            }
            if !block["input"].is_null() {
                text.push_str(" input=");
                text.push_str(&json_text(&block["input"]));
            }
        }
        "tool_result" => {
            text.push_str("(tool_result)");
            if let Some(id) = block["tool_use_id"].as_str().filter(|s| !s.is_empty()) {
                text.push_str(" tool_use_id=");
                text.push_str(id);
            }
            if block["is_error"] == true {
                text.push_str(" is_error=true");
            }
            if !block["content"].is_null() {
                text.push('\n');
                text.push_str(&json_text(&block["content"]));
            }
        }
        _ => return None,
    }
    Some(text)
}

pub(in crate::personal_keys::gateway) fn filter(payload: &mut Map<String, Value>) {
    filter_history(payload, false);
}
pub(in crate::personal_keys::gateway) fn filter_history(
    payload: &mut Map<String, Value>,
    tools: bool,
) {
    let Some(messages) = payload.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    for msg in messages {
        let assistant = msg["role"] == "assistant";
        let Some(content) = msg.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        let original_len = content.len();
        content.retain_mut(|block| {
            let text = match block["type"].as_str().unwrap_or("") {
                "text" => return tools || !block["text"].as_str().unwrap_or("").is_empty(),
                "redacted_thinking" => return false,
                "thinking" => block["thinking"].as_str().unwrap_or("").to_owned(),
                "" if block.get("thinking").is_some() => match &block["thinking"] {
                    Value::String(s) => s.clone(),
                    v => v.to_string(),
                },
                "tool_use" | "tool_result" if tools => tool_text(block).expect("tool block"),
                _ => return true,
            };
            if text.is_empty() {
                return false;
            }
            *block = json!({"type":"text","text":text});
            true
        });
        if content.is_empty() && (!tools || original_len > 0) {
            let text = if assistant {
                "(assistant content removed)"
            } else {
                "(content removed)"
            };
            content.push(json!({"type":"text","text":text}));
        }
    }
    if payload.remove("thinking").is_some()
        && let Some(context) = payload
            .get_mut("context_management")
            .and_then(Value::as_object_mut)
        && let Some(edits) = context.get_mut("edits").and_then(Value::as_array_mut)
    {
        let before = edits.len();
        edits.retain(|edit| edit["type"] != "clear_thinking_20251015");
        if before > 0 && edits.is_empty() {
            context.remove("edits");
        }
    }
}
