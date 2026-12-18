//! The client-tools-only Responses wire format, applied per upstream attempt.
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub(super) const HEADER: &str = "x-openai-internal-codex-responses-lite";
const MARKER: &str = "ws_request_header_x_openai_internal_codex_responses_lite";
type Fields = Map<String, Value>;

pub(super) fn header(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get(HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(enabled)
}

pub(super) fn http_error(reason: &str, client: bool) -> super::Error {
    if client {
        super::Error::new(
            400,
            "invalid_request_error",
            &format!("{reason}; use full Responses or send a Lite-compatible request"),
        )
    } else {
        super::wire::upstream()
    }
}

pub(super) fn ws_error(reason: String) -> super::Error {
    // RFC 6455 reserves two bytes of the close frame payload for the status.
    super::Error::new(
        400,
        "ws_invalid_lite",
        &reason[..reason.floor_char_boundary(123)],
    )
}

pub(super) fn enabled(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("true")
}

pub(super) fn marked(body: &Fields) -> bool {
    body.get("client_metadata")
        .is_some_and(|m| m[MARKER] == true || m[MARKER].as_str().is_some_and(enabled))
}

pub(super) fn remove_marker(body: &mut Fields) {
    if let Some(meta) = body
        .get_mut("client_metadata")
        .and_then(Value::as_object_mut)
    {
        meta.remove(MARKER);
    }
}

pub(super) fn native_image(body: &Fields) -> bool {
    body.get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| tools.iter().any(|t| t["type"] == "image_generation"))
        || body
            .get("tool_choice")
            .is_some_and(|c| c["type"] == "image_generation")
}

fn field<'a>(tool: &'a Value, name: &str) -> &'a str {
    tool[name].as_str().unwrap_or_default().trim()
}

fn identity(tool: &Value) -> Option<(&str, &str)> {
    let id = (field(tool, "type"), field(tool, "name"));
    (!id.0.is_empty() && !id.1.is_empty()).then_some(id)
}

// Only declaration references resolvable in this very request can enter the
// text billing path without retrieving a stored response.
pub(super) fn local_references(items: &[Value]) -> bool {
    let mut refs = items
        .iter()
        .filter(|i| i["type"] == "item_reference")
        .peekable();
    if refs.peek().is_none() {
        return true;
    }
    let ids: std::collections::HashSet<_> = items
        .iter()
        .filter(|i| i["type"] == "additional_tools")
        .filter_map(|i| i["id"].as_str())
        .filter(|id| !id.is_empty())
        .collect();
    refs.all(|item| {
        item["id"].as_str().is_some_and(|id| ids.contains(id))
            && item
                .as_object()
                .is_some_and(|o| o.keys().all(|k| k == "type" || k == "id"))
    })
}

pub(super) fn normalize_ids(items: &mut [Value]) {
    let mut ids = HashMap::new();
    for item in items.iter().filter(|i| i["type"] == "additional_tools") {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        let Some(uuid) = id.strip_prefix("at_") else {
            continue;
        };
        if uuid.len() == 36
            && uuid.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            ids.insert(id.to_owned(), id.replace('-', ""));
        }
    }
    if ids.is_empty() {
        return;
    }
    for item in items {
        if matches!(
            item["type"].as_str(),
            Some("additional_tools" | "item_reference")
        ) && let Some(id) = item["id"].as_str().and_then(|id| ids.get(id))
        {
            item["id"] = json!(id);
        }
    }
}

fn append_namespaces(items: &mut Vec<Value>, moved: Vec<Value>) -> Result<(), String> {
    let mut seen = HashMap::new();
    let mut target = None;
    for (index, item) in items
        .iter()
        .enumerate()
        .filter(|(_, i)| field(i, "type") == "additional_tools")
    {
        target.get_or_insert(index);
        if item["tools"].is_null() {
            continue;
        }
        let tools = item["tools"]
            .as_array()
            .ok_or("responses Lite input.additional_tools tools must be an array")?;
        for tool in tools {
            if let Some((kind, name)) = identity(tool)
                && seen
                    .insert((kind, name), tool)
                    .is_some_and(|previous| previous != tool)
            {
                return Err(format!(
                    "responses Lite additional_tools contains conflicting definitions for tool type {kind:?} name {name:?}"
                ));
            }
        }
    }
    let mut additions = Vec::new();
    for tool in &moved {
        if let Some((kind, name)) = identity(tool)
            && let Some(previous) = seen.insert((kind, name), tool)
        {
            if previous != tool {
                return Err(format!(
                    "responses Lite additional_tools conflicts with migrated tool type {kind:?} name {name:?}"
                ));
            }
            continue;
        }
        additions.push(tool.clone());
    }
    if let Some(index) = target {
        if !additions.is_empty() {
            let tools = &mut items[index]["tools"];
            if let Some(tools) = tools.as_array_mut() {
                tools.extend(additions);
            } else {
                *tools = Value::Array(additions);
            }
        }
    } else {
        items.push(json!({"type":"additional_tools","role":"developer","tools":additions}));
    }
    Ok(())
}

// Callers own a disposable attempt body. Failed validation never mutates ingress.
pub(super) fn normalize(body: &mut Fields) -> Result<(), String> {
    if let Some(items) = body.get_mut("input").and_then(Value::as_array_mut) {
        normalize_ids(items);
    }
    if native_image(body) {
        remove_marker(body);
        return Ok(());
    }
    let reasoning = body.entry("reasoning").or_insert(Value::Null);
    if reasoning.is_null() {
        *reasoning = json!({});
    }
    let reasoning = reasoning
        .as_object_mut()
        .ok_or("responses Lite requires reasoning to be an object")?;
    reasoning.insert("context".into(), json!("all_turns"));
    body.insert("parallel_tool_calls".into(), json!(false));

    let Some(raw) = body.get_mut("tools").filter(|t| !t.is_null()) else {
        return Ok(());
    };
    let tools = raw
        .as_array_mut()
        .ok_or("responses Lite requires tools to be an array")?;
    let mut moved = Vec::new();
    for (i, tool) in tools.iter().enumerate() {
        if let Some(s) = tool.as_str() {
            if s.trim().is_empty() {
                return Err(format!(
                    "responses Lite custom tool at index {i} must not be empty"
                ));
            }
            continue;
        }
        if !tool.is_object() {
            return Err(format!(
                "responses Lite tool at index {i} must be an object"
            ));
        }
        match field(tool, "type") {
            "function" | "custom" => (),
            "namespace" => moved.push(tool.clone()),
            "tool_search" if tool["execution"] == "client" => (),
            "tool_search" => {
                return Err(format!(
                    "responses Lite requires tool_search at index {i} to use execution=client; hosted tool search requires full Responses"
                ));
            }
            "" => return Err(format!("responses Lite tool at index {i} is missing type")),
            kind => {
                return Err(format!(
                    "responses Lite does not support top-level tool type {kind:?} at index {i}"
                ));
            }
        }
    }
    if moved.is_empty() {
        return Ok(());
    }
    tools.retain(|t| field(t, "type") != "namespace");
    if tools.is_empty() {
        body.remove("tools");
    }
    let mut items = match body.remove("input") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(text)) => vec![json!({"type":"message","role":"user","content":text})],
        Some(Value::Array(items)) => items,
        _ => {
            return Err(
                "responses Lite namespace tools require input to be a string or array".into(),
            );
        }
    };
    append_namespaces(&mut items, moved)?;
    body.insert("input".into(), Value::Array(items));
    Ok(())
}
