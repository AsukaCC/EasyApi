//! Lossless equivalences for subscription Responses requests. Keep the original
//! declarations and unknown input items available for comparison after retries.
use super::super::http::oauth::{compact_call_id, normalize_call_id, tool_call, tool_output};
use crate::personal_keys::gateway::model_list::codex_instructions;
use serde_json::{Map, Value, json};

type Body = Map<String, Value>;

pub(super) fn normalize_pair(
    before: &mut Body,
    after: &mut Body,
    mapped_model: &str,
) -> Option<String> {
    let default_allowed = before
        .get("instructions")
        .and_then(Value::as_str)
        .is_none_or(|s| s.trim().is_empty());
    for key in ["max_output_tokens", "max_completion_tokens"] {
        if !after.contains_key(key) {
            before.remove(key);
        }
    }
    if before.get("model").is_some_and(Value::is_string)
        && let Some(actual) = after.get("model").and_then(Value::as_str)
        && actual.trim() == mapped_model
    {
        before.insert("model".into(), actual.into());
    }
    let count = |b: &Body| b.get("input").and_then(Value::as_array).map_or(0, Vec::len);
    let omit = count(before) > count(after);
    canonicalize(before, omit);
    canonicalize(after, false);
    if default_allowed
        && let Some(expected) = before.get("instructions").and_then(Value::as_str)
        && let Some(actual) = after.get("instructions").and_then(Value::as_str)
        && let Some(suffix) = actual
            .strip_prefix(expected)
            .and_then(|s| s.strip_prefix("\n\n"))
        && suffix
            == codex_instructions(after.get("model").and_then(Value::as_str).unwrap_or("")).trim()
    {
        after.insert("instructions".into(), expected.into());
    }
    reconcile(before, after)
}

// Project only known, one-to-one rewrites onto the original. Normalizing both
// sides would mask collisions and broken references between calls and outputs.
fn reconcile(before: &mut Body, after: &Body) -> Option<String> {
    let src = before.get_mut("input")?.as_array_mut()?;
    let dst = after.get("input")?.as_array()?;
    if src.len() != dst.len() {
        return None;
    }
    let mut declarations: Vec<_> = src
        .iter()
        .filter(|v| v["type"] == "additional_tools")
        .map(|v| json!({"type":"additional_tools","id":v["id"]}))
        .collect();
    let original: Vec<_> = declarations.iter().map(|v| v["id"].clone()).collect();
    super::super::lite::normalize_ids(&mut declarations);
    let mapped: std::collections::HashMap<_, _> = original
        .iter()
        .zip(&declarations)
        .filter_map(|(a, b)| Some((a.as_str()?, b["id"].as_str()?)))
        .collect();
    let mut forward = std::collections::HashMap::new();
    let mut reverse = std::collections::HashMap::new();
    for (i, (a, b)) in src.iter_mut().zip(dst).enumerate() {
        if a["type"] == "message"
            && let Some(parts) = a.get_mut("content").and_then(Value::as_array_mut)
            && let Some(actual) = b["content"].as_array()
        {
            for (part, wire) in parts.iter_mut().zip(actual) {
                if part["type"] == "input_text"
                    && !part["text"].is_null()
                    && !part["text"].is_string()
                    && wire["text"] == part["text"].to_string()
                {
                    part["text"] = wire["text"].clone();
                }
            }
        }
        if matches!(
            a["type"].as_str(),
            Some("function_call" | "custom_tool_call" | "mcp_tool_call")
        ) && a["name"].as_str().is_none_or(|v| v.trim().is_empty())
            && let Some(name) = a["tool_name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    a["function"]["name"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                })
            && b["name"] == name
        {
            a["name"] = b["name"].clone();
        }
        let field = match a["type"].as_str() {
            Some("additional_tools" | "item_reference") => "id",
            Some(kind) if tool_call(kind) => "call_id",
            _ => continue,
        };
        let (Some(id), Some(actual)) = (a[field].as_str(), b[field].as_str()) else {
            continue;
        };
        if id.is_empty() || actual.is_empty() {
            continue;
        }
        if id != actual {
            if field == "id" && !id.starts_with("call_") {
                if mapped.get(id).copied() != Some(actual) {
                    continue;
                }
            } else if actual != normalize_call_id(id)
                && (id.len() <= 64 || actual != compact_call_id(id))
            {
                continue;
            }
        }
        if forward
            .insert(id.to_owned(), actual)
            .is_some_and(|prior| prior != actual)
            || reverse
                .insert(actual, id.to_owned())
                .is_some_and(|prior| prior != id)
        {
            return Some(format!("input[{i}].{field}"));
        }
        a[field] = actual.into();
    }
    None
}

fn canonicalize(body: &mut Body, omit: bool) {
    if let Some(Value::String(model)) = body.get_mut("model") {
        *model = model.trim().to_owned();
    }
    let astra = body
        .get("model")
        .and_then(Value::as_str)
        .is_some_and(crate::accounts::model_names::astra);
    if let Some(Value::Object(reasoning)) = body.get_mut("reasoning") {
        if reasoning.get("effort").is_some_and(|v| v == "minimal") {
            reasoning.insert("effort".into(), "none".into());
        }
        if !astra
            && reasoning
                .get("mode")
                .and_then(Value::as_str)
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("pro"))
            && reasoning
                .get("effort")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            reasoning.remove("mode");
            reasoning.insert("effort".into(), "max".into());
        }
    }
    tools(body);
    if let Some(Value::String(text)) = body.get("input") {
        let items = if text.trim().is_empty() {
            json!([])
        } else {
            json!([{"type":"message","role":"user","content":text}])
        };
        body.insert("input".into(), items);
    }
    let mut promoted = Vec::new();
    if let Some(Value::Array(input)) = body.get_mut("input") {
        input.retain_mut(|item| {
            if item["role"] == "system" {
                let (text, lossless) = content_text(&item["content"]);
                if !text.is_empty() {
                    promoted.push(text);
                }
                if omit && lossless {
                    return false;
                }
                item["role"] = "developer".into();
            }
            canonical_item(item);
            true
        });
    }
    if !promoted.is_empty() {
        if let Some(existing) = body
            .get("instructions")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            promoted.push(existing.to_owned());
        }
        body.insert("instructions".into(), promoted.join("\n\n").into());
    } else if body
        .get("instructions")
        .is_some_and(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()))
    {
        body.remove("instructions");
    }
}

fn tools(body: &mut Body) {
    if !body.contains_key("tools")
        && let Some(Value::Array(functions)) = body.get("functions")
    {
        let tools = functions
            .iter()
            .map(|f| json!({"type":"function","function":f}))
            .collect();
        body.insert("tools".into(), Value::Array(tools));
        body.remove("functions");
    }
    if !body.contains_key("tool_choice")
        && let Some(choice) = body.get("function_call")
    {
        let converted = match choice {
            Value::String(_) => Some(choice.clone()),
            _ => choice["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| json!({"type":"function","name":s})),
        };
        if let Some(value) = converted {
            body.insert("tool_choice".into(), value);
            body.remove("function_call");
        }
    }
    if let Some(Value::Array(tools)) = body.get_mut("tools") {
        for tool in tools.iter_mut().filter(|t| t["type"] == "function") {
            let tool = tool.as_object_mut().expect("function tool object");
            if tool.get("function").is_some_and(Value::is_object)
                && let Some(Value::Object(fields)) = tool.remove("function")
            {
                for (k, v) in fields {
                    tool.entry(k).or_insert(v);
                }
            }
        }
    }
    if let Some(choice) = body.get_mut("tool_choice")
        && choice["type"] == "function"
        && choice["function"].is_object()
    {
        let name = choice["function"]["name"].clone();
        let choice = choice.as_object_mut().expect("function choice object");
        choice.entry("name").or_insert(name);
        choice.remove("function");
    }
}

fn content_text(content: &Value) -> (String, bool) {
    if let Some(s) = content.as_str() {
        return (s.to_owned(), true);
    }
    let Some(parts) = content.as_array() else {
        return (String::new(), false);
    };
    let mut text = String::new();
    let mut lossless = true;
    for part in parts {
        if matches!(
            part["type"].as_str(),
            Some("text" | "input_text" | "output_text")
        ) && part.as_object().is_some_and(|obj| obj.len() == 2)
            && let Some(s) = part["text"].as_str()
        {
            text.push_str(s);
        } else {
            lossless = false;
        }
    }
    (text, lossless)
}

fn canonical_item(item: &mut Value) {
    if item["role"] == "tool"
        && (item["type"].is_null() || item["type"] == "message")
        && item.as_object().is_some_and(|m| {
            m.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "type" | "role" | "id" | "call_id" | "tool_call_id" | "content" | "output"
                )
            })
        })
        && !matches!((item["call_id"].as_str(), item["tool_call_id"].as_str()),(Some(a),Some(b)) if !a.is_empty() && !b.is_empty() && a!=b)
        && let Some(id) = ["call_id", "tool_call_id", "id"]
            .iter()
            .find_map(|k| item[*k].as_str().map(str::trim).filter(|s| !s.is_empty()))
        && let Some(output) = tool_output(item)
    {
        *item = json!({"type":"function_call_output","call_id":id,"output":output});
    }
    if item["type"].as_str().unwrap_or("").is_empty()
        && matches!(
            item["role"].as_str(),
            Some("user" | "assistant" | "developer")
        )
    {
        item["type"] = "message".into();
    }
    let Some(m) = item.as_object_mut() else {
        return;
    };
    match m.get("type").and_then(Value::as_str).unwrap_or("") {
        "message" => {
            m.remove("id");
            if let Some(Value::String(s)) = m.get("content") {
                m.insert("content".into(), json!([{"type":"input_text","text":s}]));
            }
            if let Some(Value::Array(parts)) = m.get_mut("content") {
                for part in parts
                    .iter_mut()
                    .filter(|p| matches!(p["type"].as_str(), Some("text" | "output_text")))
                {
                    part["type"] = "input_text".into();
                }
            }
        }
        "reasoning" => {
            m.remove("id");
            m.remove("call_id");
            if m.get("summary").is_none_or(Value::is_null) {
                m.insert("summary".into(), json!([]));
            }
        }
        "compaction_summary" => {
            m.remove("id");
        }
        kind if tool_call(kind)
            || matches!(
                kind,
                "local_shell_call"
                    | "tool_search_call"
                    | "mcp_tool_call_output"
                    | "tool_search_output"
            ) =>
        {
            if let Some(id) = ["call_id", "id"]
                .iter()
                .find_map(|k| m.get(*k)?.as_str().map(str::trim).filter(|s| !s.is_empty()))
            {
                m.insert("call_id".into(), id.into());
            }
            m.remove("id");
        }
        _ => {}
    }
}
