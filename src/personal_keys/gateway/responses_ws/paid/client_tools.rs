//! Tool declarations and history that are executed on the downstream client.
use super::{Value, valid_id};

pub(super) fn declaration(tool: &Value) -> bool {
    super::super::http::client_tool(tool, true)
        && (tool["type"] != "tool_search" || tool["execution"] == "client")
}

pub(super) fn list(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|tools| tools.iter().all(declaration))
}

pub(super) fn turn_list(value: &Value) -> bool {
    value.as_array().is_some_and(|tools| {
        tools
            .iter()
            .all(|t| t["type"] == "image_generation" || declaration(t))
    })
}

pub(super) fn choice(value: &Value, image: bool) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => {
            matches!(s.as_str(), "auto" | "none" | "required") || image && s == "image_generation"
        }
        _ => match value["type"].as_str() {
            Some("function" | "custom" | "namespace") => value["name"].is_string(),
            Some("image_generation") => image,
            Some("allowed_tools") if image => turn_list(&value["tools"]),
            Some("allowed_tools") => list(&value["tools"]),
            Some("tool_search") => value["execution"] == "client",
            _ => false,
        },
    }
}

pub(super) fn history(item: &Value) -> bool {
    if matches!(
        item["type"].as_str(),
        Some("item_reference" | "web_search_call")
    ) {
        return true;
    }
    if matches!(
        item["type"].as_str(),
        Some("compaction" | "compaction_summary")
    ) {
        return item["encrypted_content"].is_string();
    }
    if item["type"] == "reasoning" {
        return item["encrypted_content"].is_string() || item["summary"].is_array();
    }
    if item["type"] == "additional_tools" {
        return list(&item["tools"]);
    }
    if !item["call_id"].as_str().is_some_and(valid_id) {
        return false;
    }
    match item["type"].as_str() {
        Some("function_call") => item["name"].is_string() && item["arguments"].is_string(),
        Some("custom_tool_call") => item["name"].is_string() && item["input"].is_string(),
        Some("function_call_output" | "custom_tool_call_output") => {
            item["output"].is_string()
                || item["output"].as_array().is_some_and(|parts| {
                    parts
                        .iter()
                        .all(|p| p["type"] == "input_text" && p["text"].is_string())
                })
        }
        Some("tool_search_call") => item["execution"] == "client" && item["arguments"].is_object(),
        Some("tool_search_output") => list(&item["tools"]),
        _ => false,
    }
}

pub(super) fn valid_references(items: &[Value]) -> bool {
    items
        .iter()
        .filter(|item| item["type"] == "item_reference")
        .all(|item| {
            item["id"].as_str().is_some_and(valid_id)
                && item.as_object().is_some_and(|o| o.len() == 2)
        })
}

// A tool result delta needs its last settled response even when it includes an
// item_reference. A payload carrying the actual call supplies its own context.
pub(super) fn needs_tool_anchor(input: &Value) -> bool {
    let Some(items) = input.as_array() else {
        return false;
    };
    let mut has_output = false;
    for item in items {
        let has_call_id = item["call_id"]
            .as_str()
            .is_some_and(|id| !id.trim().is_empty());
        if is_output(item) {
            if !has_call_id {
                return false;
            }
            has_output = true;
        } else if is_call(item) && has_call_id {
            return false;
        }
    }
    has_output
}

pub(super) fn is_output(item: &Value) -> bool {
    matches!(
        item["type"].as_str(),
        Some(
            "function_call_output"
                | "custom_tool_call_output"
                | "tool_search_output"
                | "mcp_tool_call_output"
        )
    )
}

pub(super) fn is_call(item: &Value) -> bool {
    matches!(
        item["type"].as_str(),
        Some(
            "function_call"
                | "tool_call"
                | "custom_tool_call"
                | "tool_search_call"
                | "local_shell_call"
                | "mcp_tool_call"
        )
    )
}
