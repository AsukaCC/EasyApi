use super::capabilities::level;
use crate::accounts::default_model_rows;
use serde_json::{Value, json};

fn display(platform: &str, model: &mut Value, id: &str) {
    if let Some(row) = default_model_rows(platform).iter().find(|r| r["id"] == id) {
        model["display_name"] = row["display_name"].clone();
    }
}

fn efforts(model: &mut Value, default: &str, levels: &[&str]) {
    model["default_reasoning_level"] = json!(default);
    model["supported_reasoning_levels"] = Value::Array(levels.iter().map(|s| level(s)).collect());
}

pub(super) fn claude(model: &mut Value, lower: &str) {
    let name = lower.rsplit('/').next().unwrap_or(lower).trim();
    let name = name.strip_prefix("anthropic.").unwrap_or(name);
    display(
        "anthropic",
        model,
        match name {
            "claude-opus-4-5" => "claude-opus-4-5-20251101",
            "claude-sonnet-4-5" => "claude-sonnet-4-5-20250929",
            "claude-haiku-4-5" => "claude-haiku-4-5-20251001",
            _ => name,
        },
    );
    model["description"] = json!("Claude coding and reasoning model routed through EasySub2api.");
    model["supports_parallel_tool_calls"] = json!(true);
    let id = crate::accounts::claude_effort_id(lower);
    if id == "claude-haiku-5-5" {
        model["context_window"] = json!(1000000);
        model["max_context_window"] = json!(1000000);
    }
    let levels = crate::accounts::model_names::claude_levels(id);
    if levels.is_empty() {
        return;
    }
    efforts(model, "medium", levels);
}

use crate::accounts::grok_quota::grok_canonical;

pub(super) fn grok_image(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    let id = ["xai/", "x-ai/", "grok/"]
        .into_iter()
        .find_map(|prefix| lower.strip_prefix(prefix))
        .unwrap_or(&lower)
        .trim();
    matches!(
        grok_canonical(id),
        "grok-4.3"
            | "grok-4.5"
            | "grok-4.6"
            | "grok-build-0.1"
            | "grok-4.20-0309-reasoning"
            | "grok-4.20-0309-non-reasoning"
            | "grok-4.20-multi-agent-0309"
    )
}

pub(super) fn grok(model: &mut Value, id: &str) {
    let canonical = grok_canonical(id);
    display("grok", model, canonical);
    let window = if id.starts_with("grok-build") {
        256000
    } else {
        500000
    };
    model["context_window"] = json!(window);
    model["max_context_window"] = json!(window);
    model["supports_parallel_tool_calls"] = json!(true);
    model["description"] = json!("Grok coding and reasoning model routed through EasySub2api.");
    match canonical {
        "grok-4.6" => efforts(model, "high", &["low", "medium", "high", "xhigh"]),
        "grok-4.3"
        | "grok-4.5"
        | "grok-3-mini"
        | "grok-3-mini-fast"
        | "grok-4.20-0309-reasoning"
        | "grok-4.20-multi-agent-0309" => efforts(model, "high", &["low", "medium", "high"]),
        _ => (),
    }
}
