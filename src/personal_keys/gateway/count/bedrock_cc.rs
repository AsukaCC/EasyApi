//! Channel-level Messages conversion, after channel mapping and before beta policy/quotation.
use axum::http::{HeaderMap, HeaderValue};
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::LazyLock;

const TOOL_SEARCH: &str = "tool-search-tool-2025-10-19";
const EXAMPLES: &str = "tool-examples-2025-10-29";
const COMPUTER: &str = "computer-use-2025-11-24";

pub(in crate::personal_keys::gateway) fn supported(token: &str) -> bool {
    matches!(
        token,
        TOOL_SEARCH
            | EXAMPLES
            | COMPUTER
            | "computer-use-2025-01-24"
            | "context-1m-2025-08-07"
            | "context-management-2025-06-27"
            | "compact-2026-01-12"
            | "fine-grained-tool-streaming-2025-05-14"
    )
}

fn version(model: &str) -> (u64, u64) {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"claude-(?:haiku|sonnet|opus)-([0-9]+)(?:[-.]([0-9]+))?").unwrap()
    });
    let Some(parts) = VERSION.captures(model) else {
        return (0, 0);
    };
    let number = |i| {
        parts
            .get(i)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0)
    };
    (number(1), number(2))
}

fn filtered<'a>(tokens: impl Iterator<Item = &'a str>, injected: &[&'static str]) -> Vec<&'a str> {
    let mut result = Vec::new();
    for token in tokens.chain(injected.iter().copied()) {
        let token = if token == "advanced-tool-use-2025-11-20" {
            TOOL_SEARCH
        } else {
            token
        };
        if supported(token) && !result.contains(&token) {
            result.push(token);
        }
    }
    if result.contains(&TOOL_SEARCH) && !result.contains(&EXAMPLES) {
        result.push(EXAMPLES);
    }
    result
}

fn tool_tokens(body: &Map<String, Value>, search_supported: bool) -> Vec<&'static str> {
    let mut computer = false;
    let mut search = false;
    for tool in body
        .get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let kind = tool["type"].as_str().unwrap_or("");
        computer |= kind.starts_with("computer_20");
        search |= search_supported
            && matches!(
                kind,
                "tool_search_tool_regex_20251119" | "tool_search_tool_bm25_20251119"
            );
        for definition in [tool, &tool["function"]] {
            search |= definition["input_examples"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
                || definition["allowed_callers"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == "code_execution_20250825"));
        }
    }
    let mut tokens = Vec::new();
    if computer {
        tokens.push(COMPUTER);
    }
    if search {
        tokens.push(TOOL_SEARCH);
    }
    tokens
}

fn clean_tool_ids(body: &mut Map<String, Value>) {
    for msg in body
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for block in msg
            .get_mut("content")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let field = match block["type"].as_str() {
                Some("tool_use") => "id",
                Some("tool_result") => "tool_use_id",
                _ => continue,
            };
            if let Some(Value::String(id)) = block.get_mut(field) {
                let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
                if !id.chars().all(allowed) {
                    *id = id
                        .chars()
                        .map(|c| if allowed(c) { c } else { '_' })
                        .collect();
                }
            }
        }
    }
}

pub(super) fn apply(headers: &mut HeaderMap, body: &mut Map<String, Value>, model: &str) {
    for field in [
        "service_tier",
        "interface_geo",
        "context_management",
        "fallbacks",
        "fallback_credit_token",
    ] {
        body.remove(field);
    }
    body.entry("max_tokens").or_insert(81_920.into());
    body.entry("anthropic_version")
        .or_insert_with(|| "bedrock-2023-05-31".into());
    let model = model.to_ascii_lowercase();
    let version = version(&model);
    let fable = model.contains("claude-fable-5");
    if let Some(thinking) = body.get_mut("thinking").and_then(Value::as_object_mut) {
        let kind = thinking.get("type").and_then(Value::as_str);
        match kind {
            Some("enabled") if fable || (model.contains("opus") && version >= (4, 7)) => {
                thinking.insert("type".into(), "adaptive".into());
                thinking.remove("budget_tokens");
            }
            Some("adaptive") if fable => {
                thinking.remove("budget_tokens");
            }
            Some("enabled") => {
                thinking.entry("budget_tokens").or_insert(10_000.into());
            }
            _ => {}
        }
    }
    clean_tool_ids(body);
    let injected = tool_tokens(body, !model.contains("haiku") && version >= (4, 5));
    if let Some(field) = body.remove("anthropic_beta") {
        let tokens = filtered(
            field
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
            &injected,
        );
        if !tokens.is_empty() {
            body.insert("anthropic_beta".into(), tokens.into());
        }
    }
    if let Some(header) = headers.get("anthropic-beta").filter(|v| !v.is_empty()) {
        let raw = header.to_str().unwrap_or("").trim();
        let tokens = if let Ok(items) = serde_json::from_str::<Vec<Value>>(raw) {
            filtered(
                items.iter().filter_map(Value::as_str).map(str::trim),
                &injected,
            )
            .join(", ")
        } else {
            filtered(raw.split(',').map(str::trim), &injected).join(", ")
        };
        headers.remove("anthropic-beta");
        if !tokens.is_empty() {
            headers.insert(
                "anthropic-beta",
                HeaderValue::from_str(&tokens).expect("allowlisted ASCII tokens"),
            );
        }
    }
}

pub(super) fn invoke_beta(
    beta: Option<&HeaderValue>,
    body: &Map<String, Value>,
    model: &str,
) -> HeaderValue {
    let raw = beta.and_then(|v| v.to_str().ok()).unwrap_or("").trim();
    let model = model.to_ascii_lowercase();
    let injected = tool_tokens(body, !model.contains("haiku") && version(&model) >= (4, 5));
    let tokens = if let Ok(list) = serde_json::from_str::<Vec<Value>>(raw) {
        filtered(
            list.iter().filter_map(Value::as_str).map(str::trim),
            &injected,
        )
        .join(",")
    } else {
        filtered(raw.split(',').map(str::trim), &injected).join(",")
    };
    HeaderValue::from_str(&tokens).expect("allowlisted Bedrock tokens")
}

pub(super) fn prepare_invoke(
    body: &mut Map<String, Value>,
    model: &str,
    beta: Option<&HeaderValue>,
) {
    let tokens: Vec<_> = beta
        .and_then(|v| v.to_str().ok())
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    body.remove("anthropic_beta");
    if !tokens.is_empty() {
        body.insert("anthropic_beta".into(), tokens.into());
    }
    body.insert("anthropic_version".into(), "bedrock-2023-05-31".into());
    body.remove("metadata");
    body.remove("provider");
    for tool in body
        .get_mut("tools")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        tool.remove("custom");
    }
    // Only effort participates in the local quote. InvokeModel omits the whole object.
    if let Some(mut config) = body.remove("output_config")
        && let Some(effort) = config
            .as_object_mut()
            .and_then(|fields| fields.remove("effort"))
    {
        body.insert(
            "output_config".into(),
            serde_json::json!({"effort": effort}),
        );
    }
    if body.get("output_format").is_some_and(Value::is_object)
        && let Some(schema) = body
            .remove("output_format")
            .and_then(|mut v| v.as_object_mut()?.remove("schema"))
        && let Some(content) = body
            .get_mut("messages")
            .and_then(Value::as_array_mut)
            .and_then(|msgs| msgs.iter_mut().rev().find(|m| m["role"] == "user"))
            .and_then(|m| m.get_mut("content"))
    {
        let block = serde_json::json!({"type":"text","text":schema.to_string()});
        if let Some(blocks) = content.as_array_mut() {
            blocks.push(block);
        } else if content.is_string() {
            *content = serde_json::json!([{"type":"text","text":content},block]);
        }
    }
    let model = model.to_ascii_lowercase();
    let ttl = model.contains("claude-fable-5") || version(&model) >= (4, 5);
    let clean = |block: &mut Value| {
        if let Some(cache) = block
            .get_mut("cache_control")
            .and_then(Value::as_object_mut)
        {
            cache.remove("scope");
            if !ttl || !matches!(cache.get("ttl").and_then(Value::as_str), Some("5m" | "1h")) {
                cache.remove("ttl");
            }
        }
    };
    if let Some(system) = body.get_mut("system").and_then(Value::as_array_mut) {
        system.iter_mut().for_each(clean);
    }
    for msg in body
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(blocks) = msg.get_mut("content").and_then(Value::as_array_mut) {
            blocks.iter_mut().for_each(clean);
        }
    }
}
