//! Only a provider's explicit 400 for a supported field permits removal.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

const TOOL_CALLS: [&str; 4] = [
    "function_call",
    "tool_call",
    "custom_tool_call",
    "mcp_tool_call",
];

fn tool_call(item: &Value) -> bool {
    item["type"].as_str().is_some_and(|kind| {
        TOOL_CALLS
            .iter()
            .any(|v| v.eq_ignore_ascii_case(kind.trim()))
    })
}

pub(super) fn valid_input(
    input: &Value,
    allow_trigger: bool,
    client_tools: bool,
    grok: bool,
) -> bool {
    if let Some(items) = input.as_array() {
        return !items.is_empty()
            && super::super::lite::local_references(items)
            && items.iter().all(|item| {
                if grok && super::grok::tools::extra_replay_item(item) {
                    return true;
                }
                if super::encrypted::reasoning(item) || allow_trigger && compaction_trigger(item) {
                    return true;
                }
                if client_tools
                    && matches!(
                        item["type"].as_str(),
                        Some("tool_search_call" | "tool_search_output")
                    )
                {
                    return true;
                }
                if item["type"] == "web_search_call" {
                    return true;
                }
                if client_tools && item["type"] == "item_reference" {
                    return true;
                }
                if client_tools && item["type"] == "additional_tools" {
                    return item["tools"].as_array().is_some_and(|tools| {
                        tools.iter().all(|t| {
                            super::response_input::client_tool(t, true)
                                || grok
                                    && crate::personal_keys::gateway::grok_search::declaration(t)
                        })
                    });
                }
                if super::super::astra::configuration_update(item) || tool_call(item) {
                    return true;
                }
                if matches!(
                    item["type"].as_str(),
                    Some("function_call_output" | "custom_tool_call_output")
                ) {
                    return item["output"].is_string()
                        || client_tools && item["type"] == "custom_tool_call_output";
                }
                paid::text_message(item, true)
                    || client_tools
                        && (paid::vision_input(item)
                            || matches!(item["type"].as_str(), Some("input_text" | "text"))
                                && item["text"].is_string())
            });
    }
    paid::valid_input(input)
        || super::encrypted::reasoning(input)
        || grok && super::grok::tools::single_replay_item(input)
}

fn empty_image(part: &Value) -> bool {
    part["type"]
        .as_str()
        .is_some_and(|ty| ty.trim() == "input_image")
        && part["image_url"].as_str().is_some_and(empty_base64)
}

pub(super) use crate::personal_keys::gateway::json_body::empty_base64;

/// Only the two input positions accepted by the Responses forwarder are rewritten.
pub(super) fn strip_empty_images(input: &Value) -> Option<Value> {
    let items = input.as_array()?;
    let needs_edit = |item: &Value| {
        empty_image(item)
            || item["content"]
                .as_array()
                .is_some_and(|parts| parts.iter().any(empty_image))
    };
    if !items.iter().any(needs_edit) {
        return None;
    }
    let mut items = items.clone();
    items.retain_mut(|item| {
        if empty_image(item) {
            return false;
        }
        if let Some(parts) = item.get_mut("content").and_then(Value::as_array_mut)
            && !parts.is_empty()
        {
            parts.retain(|part| !empty_image(part));
            return !parts.is_empty();
        }
        true
    });
    Some(Value::Array(items))
}

// The original client payload is kept for admission and for rebuilding another account's request.
pub(super) fn strip_input_namespaces(input: &Value, keep_calls: bool) -> Option<Value> {
    let items = input.as_array()?;
    if !items
        .iter()
        .any(|i| i.get("namespace").is_some() && !(keep_calls && tool_call(i)))
    {
        return None;
    }
    let mut items = items.clone();
    for item in &mut items {
        if !(keep_calls && tool_call(item))
            && let Some(obj) = item.as_object_mut()
        {
            obj.remove("namespace");
        }
    }
    Some(Value::Array(items))
}

#[derive(Debug, PartialEq)]
pub(super) enum Field {
    MaxOutput,
    Namespace(usize),
    Encrypted,
}

fn grok_encrypted(doc: &Value) -> bool {
    let error = &doc["error"];
    let code = [doc["code"].as_str(), error["code"].as_str()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let message = if error.is_object() {
        [error["message"].as_str(), error["error"].as_str()]
            .into_iter()
            .flatten()
            .find(|s| !s.trim().is_empty())
    } else {
        error.as_str().or_else(|| doc["message"].as_str())
    };
    let Some(message) = message.map(str::trim).filter(|m| !m.is_empty()) else {
        return false;
    };
    let message = message.to_ascii_lowercase();
    code.eq_ignore_ascii_case("invalid_encrypted_content")
        || message.contains("encrypted_content")
            && (code.is_empty() && message.contains("decrypt")
                || code.eq_ignore_ascii_case("invalid-argument")
                    && (message.contains("decrypt") || message.contains("unmodified")))
}

impl Field {
    pub(super) fn rejected(raw: &[u8], grok: bool) -> Option<Self> {
        static PARAM: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
            r#"(?i)(?:unknown|unsupported)[ _-]+parameter\s*(?::|=|is)?\s*["']?(max_output_tokens|input\[[0-9]+\]\.namespace)(?:["']|\b)"#
        ).unwrap()
        });
        let json: Value = serde_json::from_slice(raw).ok()?;
        let error = &json["error"];
        let code = crate::accounts::openai_health::error_code(&json);
        if grok && grok_encrypted(&json)
            || !grok && code.as_deref() == Some("invalid_encrypted_content")
        {
            return Some(Self::Encrypted);
        }
        let code = code.map(|s| s.to_ascii_lowercase());
        let message = response::upstream_message(raw)
            .unwrap_or_default()
            .to_lowercase();
        if !matches!(
            code.as_deref(),
            Some("unknown_parameter" | "unsupported_parameter")
        ) && !message.contains("unknown parameter")
            && !message.contains("unsupported parameter")
        {
            return None;
        }
        let param = match error.get("param") {
            None | Some(Value::Null) => "",
            Some(p) => p.as_str()?.trim(),
        };
        let param = if param.is_empty() {
            PARAM.captures(&message)?.get(1)?.as_str()
        } else {
            param
        };
        let name = param.to_ascii_lowercase();
        if name == "max_output_tokens" {
            return Some(Self::MaxOutput);
        }
        let index = name.strip_prefix("input[")?.strip_suffix("].namespace")?;
        if !index.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        Some(Self::Namespace(index.parse().ok()?))
    }

    pub(super) fn remove(&self, bytes: &[u8]) -> serde_json::Result<Option<Vec<u8>>> {
        let mut body: Map<String, Value> = serde_json::from_slice(bytes)?;
        let changed = match *self {
            Self::Encrypted => return Ok(None),
            Self::MaxOutput => body.remove("max_output_tokens").is_some(),
            Self::Namespace(index) => body
                .get_mut("input")
                .and_then(Value::as_array_mut)
                .and_then(|items| items.get_mut(index))
                .filter(|i| tool_call(i))
                .and_then(Value::as_object_mut)
                .and_then(|o| o.remove("namespace"))
                .is_some(),
        };
        changed.then(|| serde_json::to_vec(&body)).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grok_repairs_only_explicit_ciphertext_rejections() {
        let flat = json!({"code":"invalid-argument","error":"Could not decrypt the provided encrypted_content."});
        let nested = json!({"error":{"message":"Cannot decrypt encrypted_content"}});
        for doc in [flat, nested] {
            assert_eq!(
                Field::rejected(&serde_json::to_vec(&doc).unwrap(), true),
                Some(Field::Encrypted)
            );
        }
        assert!(!grok_encrypted(
            &json!({"code":"invalid_encrypted_content"})
        ));
        assert!(!grok_encrypted(
            &json!({"code":"permission_denied","error":"Could not decrypt encrypted_content"})
        ));
        let request = json!({"input":[{"type":"reasoning","encrypted_content":"fixture"},{"type":"message","content":"hello"}],
            "prompt_cache_key":"fixture-session","model":"fixture-model"});
        let reduced =
            super::super::encrypted::grok_retry_body(&serde_json::to_vec(&request).unwrap())
                .unwrap()
                .unwrap();
        let value: Value = serde_json::from_slice(&reduced).unwrap();
        assert_eq!(
            value["input"],
            json!([{"type":"message","content":"hello"}])
        );
        assert_eq!(value["prompt_cache_key"], request["prompt_cache_key"]);
        assert_eq!(value["model"], request["model"]);
        assert!(
            super::super::encrypted::grok_retry_body(&reduced)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn empty_image_placeholders_preserve_real_media_and_tool_arguments() {
        let empty = json!({"type":" input_image ","image_url":"data:image/png;base64,  "});
        let full = json!({"type":"input_image","image_url":"data:image/png;base64,YQ=="});
        let tool = json!({"type":"function_call","arguments":{"content":[empty]}});
        let input = json!([empty, {"role":"user","content":[empty]}, {"role":"user","content":[empty,full]}, full, tool, {"content":[]}]);
        let cleaned = strip_empty_images(&input).unwrap();
        assert_eq!(
            cleaned,
            json!([{"role":"user","content":[full]},full,tool,{"content":[]}])
        );
        assert!(!valid_input(&cleaned, false, false, false));
        assert_eq!(strip_empty_images(&cleaned), None);
        assert_eq!(input.as_array().unwrap().len(), 6);
    }

    #[test]
    fn explicit_field_selection_ignores_suggestions_and_unrelated_paths() {
        for (error, expected) in [
            (
                json!({"code":"unknown_parameter","message":"Unknown parameter: max_tokens. Use max_output_tokens instead."}),
                None,
            ),
            (
                json!({"code":"invalid_request_error","message":"value must be positive","param":"max_output_tokens"}),
                None,
            ),
            (
                json!({"message":"Unsupported parameter: input[1].namespace", "param":"tools"}),
                None,
            ),
            (
                json!({"code":"unknown_parameter","param":"input[+1].namespace"}),
                None,
            ),
            (
                json!({"code":"unknown_parameter","param":"input[0].content.max_output_tokens"}),
                None,
            ),
            (
                json!({"message":"input[0].namespace is supported; Unknown parameter: 'input[1].namespace'."}),
                Some(Field::Namespace(1)),
            ),
            (
                json!({"message":"{\"error\":{\"code\":\"unsupported_parameter\"}}","param":"max_output_tokens"}),
                Some(Field::MaxOutput),
            ),
        ] {
            assert_eq!(
                Field::rejected(&serde_json::to_vec(&json!({"error":error})).unwrap(), false),
                expected
            );
        }
        let body = br#"{"input":[{"type":"message","namespace":"keep"}]}"#;
        assert!(Field::Namespace(0).remove(body).unwrap().is_none());
        assert!(Field::MaxOutput.remove(body).unwrap().is_none());
    }
}

#[test]
fn astra_update_passes_http_admission_without_unmetered_payloads() {
    let mut input = serde_json::json!([{"type":"configuration_update","reasoning":{"effort":"high"}},{"role":"user","content":"hello"}]);
    assert!(valid_input(&input, false, true, false));
    input[0]["content"] = "unaccounted".into();
    assert!(!valid_input(&input, false, true, false));
}
