//! Select the OAuth Chat-to-Responses bridge only for shapes preserved by the converter.
use serde_json::{Map, Value};

fn object_fields(v: &Value, allowed: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.keys().all(|k| allowed.contains(&k.as_str())))
}
fn named(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}
fn null_or(v: &Value, valid: impl FnOnce(&Value) -> bool) -> bool {
    v.is_null() || valid(v)
}
fn tools(v: &Value) -> bool {
    v.as_array().is_some_and(|a| {
        a.iter().all(|t| {
            let f = &t["function"];
            object_fields(t, &["type", "function"])
                && t["type"] == "function"
                && object_fields(f, &["name", "description", "parameters", "strict"])
                && named(&f["name"])
                && f["parameters"].is_object()
                && null_or(&f["description"], Value::is_string)
                && null_or(&f["strict"], Value::is_boolean)
        })
    })
}

fn calls(v: &Value) -> bool {
    v.as_array().is_some_and(|a| {
        a.iter().all(|call| {
            let f = &call["function"];
            object_fields(call, &["type", "id", "function", "index"])
                && call["type"] == "function"
                && named(&call["id"])
                && null_or(&call["index"], |n| n.as_i64().is_some_and(|n| n >= 0))
                && object_fields(f, &["name", "arguments"])
                && named(&f["name"])
                && f["arguments"]
                    .as_str()
                    .is_some_and(|s| serde_json::from_str::<Value>(s).is_ok())
        })
    })
}

fn content(v: &Value, empty_allowed: bool) -> bool {
    if let Some(s) = v.as_str() {
        return empty_allowed || !s.trim().is_empty();
    }
    let Some(parts) = v.as_array() else {
        return false;
    };
    let mut any = false;
    for p in parts {
        match p["type"].as_str().map(str::trim) {
            Some("text") => any |= named(&p["text"]),
            Some("image_url" | "input_image") => any = true,
            _ => return false,
        }
    }
    any || empty_allowed
}

fn message(m: &Value) -> bool {
    match m["role"].as_str() {
        Some("system" | "user") => {
            object_fields(m, &["role", "content"]) && content(&m["content"], false)
        }
        Some("tool") => {
            object_fields(m, &["role", "content", "tool_call_id"])
                && named(&m["tool_call_id"])
                && m["content"].as_str().is_some_and(|s| !s.is_empty())
        }
        Some("assistant") => {
            let reasoning = named(&m["reasoning_content"]);
            let has_calls = m["tool_calls"].as_array().is_some_and(|a| !a.is_empty());
            object_fields(m, &["role", "content", "reasoning_content", "tool_calls"])
                && null_or(&m["reasoning_content"], Value::is_string)
                && null_or(&m["tool_calls"], calls)
                && if m["content"].is_null() {
                    reasoning || has_calls
                } else {
                    content(
                        &m["content"],
                        reasoning || has_calls && m["content"].is_string(),
                    )
                }
        }
        _ => false,
    }
}

pub(super) fn eligible(src: &Map<String, Value>) -> bool {
    let valid = |k: &str, predicate: fn(&Value) -> bool| src.get(k).is_none_or(predicate);
    src.keys().all(|k| {
        matches!(
            k.as_str(),
            "model"
                | "messages"
                | "instructions"
                | "stream"
                | "stream_options"
                | "max_tokens"
                | "max_completion_tokens"
                | "temperature"
                | "top_p"
                | "stop"
                | "reasoning_effort"
                | "prompt_cache_key"
                | "tools"
                | "tool_choice"
                | "functions"
                | "function_call"
                | "parallel_tool_calls"
                | "response_format"
                | "service_tier"
        )
    }) && ["stop", "reasoning_effort"]
        .iter()
        .all(|k| valid(k, Value::is_null))
        && ["instructions", "prompt_cache_key", "service_tier"]
            .iter()
            .all(|k| valid(k, |v| null_or(v, Value::is_string)))
        && valid("response_format", |v| null_or(v, Value::is_object))
        && valid("tools", |v| null_or(v, tools))
        && valid("functions", |v| {
            null_or(v, |v| v.as_array().is_some_and(Vec::is_empty))
        })
        && valid("function_call", |v| {
            null_or(v, |v| {
                v.as_str()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("none"))
            })
        })
        && valid("tool_choice", |v| {
            null_or(v, |v| {
                matches!(v.as_str(), Some("none" | "auto" | "required"))
            })
        })
        && (src.get("tool_choice").is_none_or(|v| v != "required")
            || src
                .get("tools")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty()))
        && ["stream", "parallel_tool_calls"]
            .iter()
            .all(|k| valid(k, Value::is_boolean))
        && valid("stream_options", |v| {
            object_fields(v, &["include_usage"])
                && v.get("include_usage").is_none_or(Value::is_boolean)
        })
        && !(src.contains_key("max_tokens") && src.contains_key("max_completion_tokens"))
        && ["max_tokens", "max_completion_tokens"]
            .iter()
            .all(|k| valid(k, |v| v.as_i64().is_some_and(|n| n >= 128)))
        && ["temperature", "top_p"]
            .iter()
            .all(|k| valid(k, Value::is_number))
        && src
            .get("messages")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty() && a.iter().all(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bridge_requires_lossless_fields_and_matches_limit_boundary() {
        let message = json!({"role":"user","content":"fixture"});
        let mut body =
            json!({"model":"grok-4.6","messages":[message],"max_tokens":128,"stop":null});
        assert!(eligible(body.as_object().unwrap()));
        for (field, value) in [
            ("stop", json!(["end"])),
            ("reasoning_effort", json!("low")),
            ("max_tokens", json!(127)),
            ("max_completion_tokens", json!(128)),
            ("metadata", json!({})),
            ("tool_choice", json!("required")),
            ("stream_options", json!({"other":false})),
            (
                "messages",
                json!([{"role":"user","content":"ok","name":"keep"}]),
            ),
            (
                "messages",
                json!([{"role":"assistant","tool_calls":[{"type":"function","id":"a","function":{"name":"run","arguments":"{"}}]}]),
            ),
        ] {
            let mut raw = body.clone();
            raw[field] = value;
            assert!(!eligible(raw.as_object().unwrap()), "{field}");
        }
        body["tools"] = json!([{"type":"function","function":{"name":"lookup","parameters":{"type":"object"}}}]);
        body["tool_choice"] = "required".into();
        body["messages"] = json!([{"role":"assistant","tool_calls":[{"id":"c","type":"function","function":{"name":"lookup","arguments":"{}"}}]},
            {"role":"tool","tool_call_id":"c","content":"result"}]);
        assert!(eligible(body.as_object().unwrap()));
    }
}
