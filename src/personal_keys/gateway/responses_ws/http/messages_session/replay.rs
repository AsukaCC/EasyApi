//! Preserve complete tool exchanges when bounding a full Messages replay.
use super::*;
use serde_json::json;

fn tools(message: &Value) -> impl Iterator<Item = (bool, &str)> {
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let (is_use, id) = match b["type"].as_str()? {
                "tool_use" => (true, b["id"].as_str()?),
                "tool_result" => (false, b["tool_use_id"].as_str()?),
                _ => return None,
            };
            (!id.is_empty()).then_some((is_use, id))
        })
}

pub(super) fn start(messages: &[Value]) -> usize {
    let mut start = messages.len().saturating_sub(12);
    if start == 0 {
        return 0;
    }
    let mut first = HashMap::new();
    for (i, msg) in messages.iter().enumerate() {
        for tool in tools(msg) {
            first.entry(tool).or_insert(i);
        }
    }
    // Scan backwards only once, extending the retained suffix as dependencies are found.
    let mut i = messages.len();
    while i > start {
        i -= 1;
        for (is_use, id) in tools(&messages[i]) {
            if let Some(pos) = first.get(&(!is_use, id)) {
                start = start.min(*pos);
            }
        }
    }
    start
}

const MARKER: &str = "<sub2api-claude-code-todo-guard>";
const INSTRUCTION: &str = concat!(
    "<sub2api-claude-code-todo-guard>\n",
    "When using Claude Code todo or task tracking tools, keep the visible task list consistent. ",
    "Do not send final or summary text while any item remains in_progress. ",
    "Before finishing, asking the user to choose, or reporting a blocker, update the todo list so completed work is completed and deferred work is pending/open; ",
    "leave an item in_progress only when active work will continue in the same turn.\n</sub2api-claude-code-todo-guard>"
);

fn instruction() -> Value {
    json!({"type":"message","role":"developer","content":[{"type":"input_text","text":INSTRUCTION}]})
}

pub(in super::super) fn guard(items: &mut Vec<Value>) -> bool {
    let contains_marker = |item: &Value| {
        let content = &item["content"];
        content.as_str().is_some_and(|s| s.contains(MARKER))
            || content.as_array().is_some_and(|parts| {
                parts
                    .iter()
                    .any(|p| p["text"].as_str().is_some_and(|s| s.contains(MARKER)))
            })
    };
    if items.is_empty() || items.iter().any(contains_marker) {
        return false;
    }
    let pos = items
        .iter()
        .take_while(|v| v["type"] == "message" && v["role"] == "developer")
        .count();
    items.insert(pos, instruction());
    true
}

fn window(original: &Map<String, Value>) -> Option<Value> {
    let start = start(original.get("messages")?.as_array()?);
    if start == 0 {
        return None;
    }
    let mut items = super::super::provider_messages::responses_history(original, start);
    guard(&mut items);
    Some(items.into())
}

pub(in super::super) fn input(full: &[Value], original: &Map<String, Value>, turn: &Turn) -> Value {
    if turn.previous.is_none()
        && !turn.disabled
        && let Some(input) = window(original)
    {
        return input;
    }
    let start = if turn.previous.is_some() {
        latest(full)
    } else {
        0
    };
    let mut items = full[start..].to_vec();
    guard(&mut items);
    items.into()
}

pub(in super::super) fn retry(
    bytes: axum::body::Bytes,
    original: &Map<String, Value>,
    disabled: bool,
) -> super::super::Result<axum::body::Bytes> {
    if !disabled && let Some(input) = window(original) {
        let mut body: Map<String, Value> = serde_json::from_slice(&bytes)?;
        body.insert("input".into(), input);
        return Ok(serde_json::to_vec(&body)?.into());
    }
    Ok(bytes)
}
pub(in super::super) fn full(items: &[Value], original: &Map<String, Value>) -> (Value, usize) {
    let mut items = items.to_vec();
    let inserted = guard(&mut items);
    // A stale-ID replay can drop a client-supplied marker and add the larger instruction.
    let extra = if !inserted
        && original["messages"]
            .as_array()
            .is_some_and(|m| m.len() > 12)
    {
        instruction().to_string().len() + 1
    } else {
        0
    };
    (items.into(), extra)
}
