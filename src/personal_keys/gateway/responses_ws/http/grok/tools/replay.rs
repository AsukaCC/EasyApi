use super::{name, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub(in crate::personal_keys::gateway::responses_ws) fn output(item: &Value) -> bool {
    matches!(text(item, "role"), "tool" | "function")
        || matches!(
            text(item, "type"),
            "function_call_output"
                | "custom_tool_call_output"
                | "tool_search_output"
                | "tool_search_call_output"
        )
}

pub(super) fn string(value: &Value, fallback: &str) -> String {
    match value {
        Value::Null => fallback.into(),
        Value::String(s) if s.trim().is_empty() => fallback.into(),
        Value::String(s) => s.clone(),
        _ => value.to_string(),
    }
}

fn first<'a>(item: &'a Value, keys: &[&str]) -> &'a Value {
    keys.iter()
        .filter_map(|k| item.get(k))
        .find(|v| !v.is_null())
        .unwrap_or(&Value::Null)
}

// Responses history may contain completed assistant text and image-bearing messages.
pub(super) fn message(item: &Value) -> bool {
    let kind = text(item, "type");
    let role = text(item, "role");
    matches!(kind, "" | "message")
        && (matches!(role, "user" | "assistant" | "system" | "developer")
            || kind == "message" && role.is_empty())
        && (item["content"].is_string()
            || item["content"].as_array().is_some_and(|parts| {
                parts.iter().all(|p| match text(p, "type") {
                    "text" | "input_text" | "output_text" => p["text"].is_string(),
                    "input_image" | "image_url" => true,
                    _ => false,
                })
            }))
}

fn keep_part(part: &Value) -> bool {
    if !matches!(text(part, "type"), "input_image" | "image_url") {
        return !text(part, "text").is_empty();
    }
    if ["file_id", "file_data"]
        .iter()
        .any(|k| !text(part, k).is_empty())
    {
        return true;
    }
    let image = first(part, &["image_url", "file_url"]);
    image
        .as_str()
        .or_else(|| image["url"].as_str())
        .map(str::trim)
        .is_some_and(|url| !url.is_empty() && !super::super::super::repair::empty_base64(url))
}

fn normalize_message(item: &mut Value) -> bool {
    if !message(item) {
        return true;
    }
    item["type"] = "message".into();
    if text(item, "role").is_empty() {
        item["role"] = "user".into();
    }
    if let Some(parts) = item["content"].as_array_mut() {
        parts.retain(keep_part);
        if parts.is_empty() {
            return false;
        }
    } else if text(item, "content").is_empty() {
        return false;
    }
    if text(item, "role") == "assistant"
        && (text(item, "id").is_empty() || text(item, "status").is_empty())
    {
        if let Some(parts) = item["content"]
            .as_array()
            .filter(|parts| parts.iter().all(|p| text(p, "type") == "output_text"))
        {
            item["content"] = parts
                .iter()
                .filter_map(|p| p["text"].as_str())
                .collect::<String>()
                .into();
        }
        let obj = item.as_object_mut().unwrap();
        obj.remove("id");
        obj.remove("status");
    }
    true
}

pub(super) fn normalize(items: &mut Vec<Value>) {
    let mut aliases: HashMap<String, Option<String>> = HashMap::new();
    let mut pending = Vec::new();
    let reserved = items
        .iter()
        .flat_map(|item| {
            ["call_id", "tool_call_id", "id"]
                .into_iter()
                .map(|k| text(item, k))
                .filter(|s| s.starts_with("grok_replay_call_"))
                .map(str::to_owned)
        })
        .collect::<HashSet<_>>();
    let mut next = 0usize;
    let mut synthetic = || loop {
        next += 1;
        let id = format!("grok_replay_call_{next}");
        if !reserved.contains(&id) {
            break id;
        }
    };
    for item in items.iter_mut() {
        if output(item) {
            continue;
        }
        let kind = text(item, "type");
        if matches!(kind, "message" | "reasoning" | "image_generation_call") {
            item.as_object_mut().unwrap().remove("call_id");
        } else if matches!(
            kind,
            "function_call" | "custom_tool_call" | "tool_search_call"
        ) {
            let id = ["call_id", "tool_call_id"]
                .into_iter()
                .map(|k| text(item, k))
                .find(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(&mut synthetic);
            pending.push(id.clone());
            for alias in [id.as_str(), text(item, "tool_call_id"), text(item, "id")]
                .into_iter()
                .filter(|s| !s.is_empty())
            {
                aliases
                    .entry(alias.to_owned())
                    .and_modify(|known| {
                        if known.as_deref() != Some(&id) {
                            *known = None;
                        }
                    })
                    .or_insert_with(|| Some(id.clone()));
            }
            let named = name(item);
            let named = if !named.is_empty() {
                named
            } else if kind == "tool_search_call" {
                "tool_search"
            } else {
                "unknown_tool"
            }
            .to_owned();
            let args = item
                .get("arguments")
                .filter(|v| !v.is_null())
                .or_else(|| item["function"].get("arguments").filter(|v| !v.is_null()));
            let arguments = match args {
                Some(v) => string(v, "{}"),
                None if item.get("input").is_some() => {
                    json!({"input":first(item,&["input","query"])}).to_string()
                }
                None => string(&item["query"], "{}"),
            };
            item["type"] = "function_call".into();
            item["call_id"] = id.into();
            item["name"] = named.into();
            item["arguments"] = arguments.into();
            let obj = item.as_object_mut().unwrap();
            for k in [
                "id",
                "status",
                "tool_call_id",
                "function",
                "input",
                "query",
                "execution",
            ] {
                obj.remove(k);
            }
        }
    }
    let mut consumed = HashSet::new();
    let mut pending = pending.into_iter();
    let mut media = super::media::Pending::default();
    for mut item in std::mem::take(items) {
        if !item.is_object() {
            media.flush(items);
            if let Some(value) = item.as_str().filter(|s| !s.trim().is_empty()) {
                items.push(json!({"type":"message","role":"user","content":value}));
            }
            continue;
        }
        if matches!(text(&item, "type"), "text" | "input_text" | "output_text") {
            media.flush(items);
            let content = text(&item, "text");
            if content.is_empty() {
                continue;
            }
            let role = text(&item, "role");
            item = json!({"type":"message","role":if role.is_empty() {"user"} else {role},"content":content});
        }
        if super::super::compact_history(&item) {
            media.flush(items);
            let encrypted = text(&item, "encrypted_content");
            if !encrypted.is_empty() {
                items.push(json!({"type":"reasoning","summary":[],"encrypted_content":encrypted}));
            }
            let summary = item["summary"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|part| text(part, "text"))
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if !summary.is_empty() {
                items.push(json!({"type":"message","role":"user","content":[{
                    "type":"input_text","text":format!("<conversation_summary>\n{summary}\n</conversation_summary>")
                }]}));
            }
            continue;
        }
        if !output(&item) {
            media.flush(items);
            if normalize_message(&mut item) {
                if item["type"] == "message" {
                    item.as_object_mut().unwrap().remove("call_id");
                }
                items.push(item);
            }
            continue;
        }
        let explicit = ["call_id", "tool_call_id"]
            .into_iter()
            .map(|k| text(&item, k))
            .find(|s| !s.is_empty());
        let alias = explicit.unwrap_or_else(|| text(&item, "id"));
        let id = match (aliases.get(alias), explicit) {
            (Some(Some(id)), _) => id.clone(),
            (_, Some(id)) => id.to_owned(),
            (Some(None), None) => synthetic(),
            _ => pending
                .find(|id| !consumed.contains(id))
                .unwrap_or_else(&mut synthetic),
        };
        consumed.insert(id.clone());
        media.append(&id, &mut item);
        items.push(json!({"type":"function_call_output","call_id":id,
            "output":string(first(&item,&["output","content","results"]),"(empty)")}));
    }
    media.flush(items);
}
