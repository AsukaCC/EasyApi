use axum::http::HeaderMap;
use regex::Regex;
use serde_json::{Map, Value};
use std::{collections::HashMap, sync::LazyLock};

static CLI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^claude-cli/([0-9]+\.[0-9]+\.[0-9]+)").unwrap());
static LEGACY_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^user_[a-fA-F0-9]{64}_account_[a-fA-F0-9-]*_session_[a-fA-F0-9-]{36}$").unwrap()
});

pub(super) fn agent_version(headers: &HeaderMap) -> Option<&str> {
    let agent = headers.get("user-agent")?.to_str().ok()?;
    Some(CLI.captures(agent)?.get(1)?.as_str())
}

pub(super) fn version<'a>(headers: &'a HeaderMap, body: &Map<String, Value>) -> Option<&'a str> {
    let version = agent_version(headers)?;
    if body.get("max_tokens").and_then(Value::as_u64) == Some(1) {
        return Some(version);
    }
    if !["x-app", "anthropic-version", "anthropic-beta"]
        .iter()
        .all(|name| headers.get(*name).is_some_and(|h| !h.is_empty()))
    {
        return None;
    }
    metadata_user_id(body)?;
    body.get("system")?
        .as_array()?
        .iter()
        .any(official_prompt)
        .then_some(version)
}

pub(super) fn metadata_user_id(body: &Map<String, Value>) -> Option<&str> {
    let original = body.get("metadata")?.get("user_id")?.as_str()?;
    let id = original.trim();
    if id.starts_with('{') {
        let fields: HashMap<String, Value> = serde_json::from_str(id).ok()?;
        let field = |key: &str| {
            fields
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, v)| v)
        };
        if !["device_id", "session_id"].iter().all(|key| {
            field(key)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
        }) || field("account_uuid").is_some_and(|v| !v.is_null() && !v.is_string())
        {
            return None;
        }
    } else if !LEGACY_ID.is_match(id) {
        return None;
    }
    Some(original)
}

const TEMPLATES: [&str; 6] = [
    "You are Claude Code, Anthropic's official CLI for Claude.",
    "You are a Claude agent, built on Anthropic's Claude Agent SDK.",
    "You are Claude Code, Anthropic's official CLI for Claude, running within the Claude Agent SDK.",
    "You are a file search specialist for Claude Code, Anthropic's official CLI for Claude.",
    "You are a helpful AI assistant tasked with summarizing conversations.",
    "You are an interactive CLI tool that helps users",
];

fn official_prompt(block: &Value) -> bool {
    let Some(text) = block["text"].as_str() else {
        return false;
    };
    if text.starts_with("x-anthropic-billing-header") && text.contains("cc_entrypoint=") {
        return true;
    }
    if block["type"] == "text"
        && text.len() >= 10000
        && text.starts_with("You are a security monitor for autonomous AI coding agents.")
        && [
            "## Threat Model",
            "- `<transcript>`:",
            "## HARD BLOCK",
            "## SOFT BLOCK",
            "## Classification Process",
            "## Output Format",
            "<block>yes</block>",
            "<block>no</block>",
        ]
        .iter()
        .all(|s| text.contains(s))
    {
        return true;
    }
    let mut letters = text
        .split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .map(|c| c.to_lowercase().next().unwrap_or(c));
    // A prompt with more than three times the longest template's bigrams
    // cannot reach the upstream Dice threshold of one half.
    let limit = 3 * TEMPLATES.iter().map(|s| s.len() - 1).max().unwrap() + 1;
    let input: Vec<_> = letters.by_ref().take(limit + 1).collect();
    if input.len() > limit || input.len() < 2 {
        return false;
    }
    let mut counts = HashMap::new();
    for pair in input.windows(2) {
        *counts.entry((pair[0], pair[1])).or_insert(0usize) += 1;
    }
    TEMPLATES.iter().any(|template| {
        let mut remaining = counts.clone();
        let mut matches = 0;
        for pair in template.as_bytes().windows(2) {
            let key = (
                pair[0].to_ascii_lowercase() as char,
                pair[1].to_ascii_lowercase() as char,
            );
            if let Some(n) = remaining.get_mut(&key)
                && *n > 0
            {
                *n -= 1;
                matches += 1;
            }
        }
        4 * matches >= input.len() + template.len() - 2
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identifies_cli_probe_and_message_without_applying_bounds_to_other_clients() {
        let mut headers = HeaderMap::new();
        let mut body = json!({"max_tokens":1,"model":"fixture"});
        let check =
            |h: &HeaderMap, b: &Value| version(h, b.as_object().unwrap()) == Some("2.1.193");
        headers.insert("user-agent", "sdk/2.1.193".parse().unwrap());
        assert!(!check(&headers, &body));
        headers.insert(
            "user-agent",
            "Claude-CLI/2.1.193 (external)".parse().unwrap(),
        );
        assert!(check(&headers, &body));
        body["max_tokens"] = 16.into();
        assert!(!check(&headers, &body));
        for name in ["x-app", "anthropic-beta", "anthropic-version"] {
            headers.insert(name, "fixture".parse().unwrap());
        }
        body["metadata"] = json!({"user_id":r#"{"device_id":"fixture","session_id":"session"}"#});
        body["system"] = json!([{"type":"text","text":"You are   Claude Code, Anthropic's official CLI for Claude."}]);
        assert!(check(&headers, &body));
        body["metadata"]["user_id"] = "incomplete".into();
        assert!(!check(&headers, &body));
    }
}
