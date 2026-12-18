//! Native Responses text and tool conversion for a non-passthrough OpenAI OAuth account.
use super::parameters;
use crate::personal_keys::gateway::model_list::codex_instructions;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(in crate::personal_keys::gateway::responses_ws) fn normalize_call_id(id: &str) -> String {
    let candidate = if id.starts_with("fc") {
        id.to_owned()
    } else {
        format!("fc_{}", id.strip_prefix("call_").unwrap_or(id))
    };
    if candidate.len() <= 64 {
        return candidate;
    }
    compact_call_id(&candidate)
}

pub(in crate::personal_keys::gateway::responses_ws) fn compact_call_id(candidate: &str) -> String {
    let digest = Sha256::new()
        .chain_update(b"sub2api:codex-call-id:v1:")
        .chain_update(candidate)
        .finalize();
    format!("fc_{}", &hex::encode(digest)[..61])
}

pub(in crate::personal_keys::gateway::responses_ws) fn tool_call(kind: &str) -> bool {
    matches!(
        kind,
        "function_call"
            | "tool_call"
            | "custom_tool_call"
            | "mcp_tool_call"
            | "function_call_output"
            | "custom_tool_call_output"
    )
}

// A mixed tool result is a sequence, not a concatenated text reply.
pub(in crate::personal_keys::gateway::responses_ws) fn tool_output(item: &Value) -> Option<Value> {
    let content = &item["content"];
    if content.is_null() {
        return item["output"].as_str().map(Value::from);
    }
    let result = if content.is_string() {
        content.clone()
    } else {
        let mut mixed = false;
        let mut parts = content.as_array()?.clone();
        for part in &mut parts {
            match part["type"].as_str()? {
                "input_image" | "input_file" => mixed = true,
                "text" | "input_text" | "output_text"
                    if part.as_object()?.len() == 2 && part["text"].is_string() =>
                {
                    part["type"] = "input_text".into()
                }
                _ => return None,
            }
        }
        if mixed {
            return item["output"].is_null().then_some(Value::Array(parts));
        }
        Value::String(parts.iter().filter_map(|p| p["text"].as_str()).collect())
    };
    item.get("output")
        .is_none_or(|v| v == &result)
        .then_some(result)
}

fn normalize_input(
    items: &mut Vec<Value>,
    continuation: bool,
    omit_system: bool,
    preserve_ids: bool,
) -> Vec<String> {
    super::super::lite::normalize_ids(items);
    let mut system = Vec::new();
    items.retain_mut(|item| {
        if item["role"] == "tool"
            && let Some(id) = ["call_id", "tool_call_id", "id"]
                .iter()
                .find_map(|k| item[*k].as_str().map(str::trim).filter(|s| !s.is_empty()))
        {
            let output =
                tool_output(item).unwrap_or_else(|| Value::String(item["content"].to_string()));
            *item = json!({"type":"function_call_output","call_id":id,"output":output});
        }
        let Some(m) = item.as_object_mut() else {
            return true;
        };
        if m.get("role").and_then(Value::as_str) == Some("system") {
            let text = match m.get("content") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter(|p| {
                        matches!(
                            p["type"].as_str(),
                            Some("text" | "input_text" | "output_text")
                        )
                    })
                    .filter_map(|p| p["text"].as_str())
                    .collect(),
                _ => String::new(),
            };
            if !text.is_empty() {
                system.push(text);
            }
            if omit_system
                && m.get("content").is_some_and(|v| {
                    v.is_string()
                        || v.as_array().is_some_and(|parts| {
                            parts.iter().all(|p| {
                                matches!(
                                    p["type"].as_str(),
                                    Some("text" | "input_text" | "output_text")
                                ) && p["text"].is_string()
                                    && p.as_object().is_some_and(|o| o.len() == 2)
                            })
                        })
                })
            {
                return false;
            }
            m.insert("role".into(), json!("developer"));
        }
        if matches!(
            m.get("role").and_then(Value::as_str),
            Some("developer" | "user" | "assistant")
        ) && let Some(Value::Array(parts)) = m.get_mut("content")
        {
            for part in parts {
                if matches!(
                    part["type"].as_str(),
                    Some("input_text" | "output_text" | "text")
                ) && !part["text"].is_null()
                    && !part["text"].is_string()
                {
                    part["text"] = Value::String(part["text"].to_string());
                }
            }
        }
        let kind = m.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "reasoning" {
            m.remove("id");
            if m.get("summary").is_none_or(Value::is_null) {
                m.insert("summary".into(), json!([]));
            }
            return true;
        }
        let declaration_or_reference = matches!(kind, "additional_tools" | "item_reference");
        let is_call = tool_call(kind);
        let call_input = is_call && !kind.ends_with("_output");
        let needs_name = matches!(kind, "function_call" | "custom_tool_call" | "mcp_tool_call");
        let id_prefix = if call_input {
            Some("fc")
        } else if kind == "message" {
            Some("msg")
        } else {
            None
        };
        if is_call {
            let id = m
                .get("call_id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    m.get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                });
            if let Some(id) = id {
                let id = if preserve_ids && id.len() > 64 {
                    compact_call_id(id)
                } else if preserve_ids {
                    id.to_owned()
                } else {
                    normalize_call_id(id)
                };
                m.insert("call_id".into(), json!(id));
            }
        } else {
            m.remove("call_id");
        }
        if needs_name
            && m.get("name")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            let name = m
                .get("tool_name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| m.get("function")?.get("name")?.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("tool");
            m.insert("name".into(), json!(name));
        }
        if !declaration_or_reference
            && (!continuation
                || id_prefix.is_some_and(|p| {
                    m.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.is_empty() && (id.len() > 64 || !id.starts_with(p)))
                }))
        {
            m.remove("id");
        }
        true
    });
    system
}

fn normalize_tools(tools: &mut Vec<Value>) {
    tools.retain_mut(|tool| {
        if tool["type"] != "function" || tool["name"].as_str().is_some_and(|s| !s.trim().is_empty())
        {
            return true;
        }
        let Some(function) = tool["function"].as_object() else {
            return false;
        };
        let fields: Map<_, _> = ["name", "description", "parameters", "strict"]
            .into_iter()
            .filter_map(|k| {
                let v = function.get(k)?;
                if tool.get(k).is_some()
                    || matches!(k, "name" | "description")
                        && v.as_str().is_none_or(|s| s.trim().is_empty())
                {
                    return None;
                }
                Some((k.to_owned(), v.clone()))
            })
            .collect();
        tool.as_object_mut().unwrap().extend(fields);
        true
    });
}

pub(super) fn body(
    fields: BTreeMap<&str, &Value>,
    requested: &str,
    compact: bool,
    normalize_limits: bool,
    effort_models: &[&str],
) -> serde_json::Result<(Vec<u8>, Option<u64>, Option<&'static str>)> {
    transform(
        fields,
        Inlet::Responses(requested),
        compact,
        normalize_limits,
        effort_models,
    )
}

pub(super) fn chat_body(
    wire: &Value,
    models: &[&str],
) -> serde_json::Result<(Vec<u8>, Option<u64>, Option<&'static str>)> {
    let fields = wire
        .as_object()
        .expect("converted Responses request")
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    transform(fields, Inlet::Chat, false, false, models)
}

enum Inlet<'a> {
    Responses(&'a str),
    Chat,
    Messages,
}
pub(super) fn messages_body(
    fields: BTreeMap<&str, &Value>,
    models: &[&str],
) -> serde_json::Result<(Vec<u8>, Option<u64>, Option<&'static str>)> {
    transform(fields, Inlet::Messages, false, false, models)
}
fn transform(
    mut fields: BTreeMap<&str, &Value>,
    inlet: Inlet<'_>,
    compact: bool,
    normalize_limits: bool,
    effort_models: &[&str],
) -> serde_json::Result<(Vec<u8>, Option<u64>, Option<&'static str>)> {
    let native = fields.contains_key("max_output_tokens");
    for key in [
        "max_output_tokens",
        "max_completion_tokens",
        "temperature",
        "top_p",
        "frequency_penalty",
        "presence_penalty",
    ] {
        fields.remove(key);
    }
    if normalize_limits {
        if native {
            fields.remove("max_tokens");
        }
        parameters::normalize(&mut fields);
    }
    let functions = fields.remove("functions");
    let function_call = fields.remove("function_call");
    let mut wire = fields;
    let mut instructions = wire
        .get("instructions")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| match inlet {
            Inlet::Responses(model) => codex_instructions(model).trim(),
            _ => "",
        })
        .to_owned();
    let mut tools = wire.get("tools").and_then(|v| v.as_array()).cloned();
    let choice = wire.get("tool_choice").copied();
    let input = wire
        .get("input")
        .and_then(|v| v.as_array())
        .cloned()
        .map(|mut items| {
            let continuation = tools.as_ref().is_some_and(|t| !t.is_empty())
                || choice.is_some_and(|v| match v {
                    Value::Object(obj) => !obj.is_empty(),
                    Value::String(s) => !s.trim().is_empty(),
                    _ => false,
                })
                || items
                    .iter()
                    .any(|v| v["type"].as_str().is_some_and(tool_call));
            let omit_system = matches!(inlet, Inlet::Chat)
                && !wire.get("text").is_some_and(|v| {
                    v["format"]["type"]
                        .as_str()
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case("json_object"))
                });
            let mut system = normalize_input(
                &mut items,
                continuation,
                omit_system,
                matches!(inlet, Inlet::Messages),
            );
            if !system.is_empty() {
                if !instructions.is_empty() {
                    system.push(std::mem::take(&mut instructions));
                }
                instructions = system.join("\n\n");
            }
            if matches!(inlet, Inlet::Messages)
                && wire
                    .get("model")
                    .and_then(|v| v.as_str())
                    .is_some_and(super::chat_bridge::cache::automatic)
            {
                super::messages_session::replay::guard(&mut items);
            }
            Value::Array(items)
        });
    if let Some(input) = &input {
        wire.insert("input", input);
    }
    let instructions = Value::String(instructions);
    wire.insert("instructions", &instructions);
    if let Some(functions) = functions.and_then(Value::as_array) {
        tools = Some(
            functions
                .iter()
                .map(|f| json!({"type":"function","function":f}))
                .collect(),
        );
    }
    let legacy_choice = function_call.and_then(|v| match v {
        Value::String(_) => Some(v.clone()),
        _ => v["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|name| json!({"type":"function","name":name})),
    });
    if let Some(choice) = &legacy_choice {
        wire.insert("tool_choice", choice);
    }
    let choice = legacy_choice.as_ref().or(choice);
    if let Some(tools) = &mut tools {
        normalize_tools(tools);
    }
    let tools = tools.map(Value::Array);
    if let Some(tools) = &tools {
        wire.insert("tools", tools);
    }
    let choice = choice.and_then(|v| {
        let kind = v.get("type")?.as_str()?.trim();
        if kind.is_empty() {
            return None;
        }
        let available = tools
            .as_ref()
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if kind != "function" {
            return (!available.iter().any(|t| t["type"] == kind)).then(|| json!("auto"));
        }
        let name = v["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| v["function"]["name"].as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty()
            || !available.iter().any(|t| {
                t["type"] == "function" && t["name"].as_str().is_some_and(|s| s.trim() == name)
            })
        {
            return Some(json!("auto"));
        }
        let mut choice = v.clone();
        choice["name"] = json!(name);
        choice.as_object_mut().unwrap().remove("function");
        Some(choice)
    });
    if let Some(choice) = &choice {
        wire.insert("tool_choice", choice);
    }
    let reasoning = wire
        .get("reasoning")
        .filter(|v| v["effort"].as_str().is_some_and(|s| s.trim() == "minimal"))
        .map(|v| {
            let mut reasoning = (*v).clone();
            reasoning["effort"] = json!(if wire
                .get("model")
                .and_then(|v| v.as_str())
                .is_some_and(crate::accounts::model_names::astra)
            {
                "low"
            } else {
                "none"
            });
            reasoning
        });
    if let Some(reasoning) = &reasoning {
        wire.insert("reasoning", reasoning);
    }
    let include = if !compact
        && wire
            .get("reasoning")
            .and_then(|v| v.as_object())
            .is_some_and(|r| !r.is_empty())
    {
        match wire.get("include").copied() {
            None | Some(Value::Null) => Some(json!(["reasoning.encrypted_content"])),
            Some(Value::Array(values))
                if !values.iter().any(|v| v == "reasoning.encrypted_content") =>
            {
                let mut values = values.clone();
                values.push(json!("reasoning.encrypted_content"));
                Some(Value::Array(values))
            }
            _ => None,
        }
    } else {
        None
    };
    if let Some(include) = &include {
        wire.insert("include", include);
    }
    let max = wire.get("max_output_tokens").and_then(|v| v.as_u64());
    let effective = super::super::effort::http(&wire, effort_models);
    Ok((
        parameters::codex_wire(wire, compact, false)?,
        max,
        effective,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_oauth_promotes_plain_system_history_and_keeps_json_instructions_visible() {
        let mut v = json!({"model":"gpt-4.1","input":[{"role":"system","content":"Use JSON."},{"role":"user","content":"hello"}],
            "max_output_tokens":128,"stream":true,"store":false,"include":["reasoning.encrypted_content"]});
        for json_object in [false, true] {
            if json_object {
                v["text"] = json!({"format":{"type":"json_object"}});
            }
            let (wire, max, _) = chat_body(&v, &["gpt-4.1"]).unwrap();
            let body: Value = serde_json::from_slice(&wire).unwrap();
            assert_eq!(max, None);
            assert_eq!(body["instructions"], "Use JSON.");
            assert_eq!(
                body["input"][0]["role"],
                if json_object { "developer" } else { "user" }
            );
        }
        v["input"] = json!([{"role":"user","content":"hello"}]);
        let (wire, _, _) = chat_body(&v, &["gpt-4.1"]).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&wire).unwrap()["instructions"],
            ""
        );
    }

    #[test]
    fn native_oauth_promotes_system_text_and_preserves_tool_pairs() {
        let call_id = "long".repeat(30);
        let original = json!({"model":"gpt-4.1","instructions":"Keep the format.","reasoning":{"effort":"minimal"},
            "temperature":0.2,"max_output_tokens":3,"tools":[{"type":"function","function":{"name":"lookup","strict":false}}],
            "tool_choice":{"type":"function","function":{"name":"lookup"}},
            "input":[{"role":"system","content":[{"type":"input_text","text":"Use JSON."}]},
                {"type":"function_call","id":"invalid","call_id":call_id,"function":{"name":"lookup"}},
                {"type":"function_call_output","call_id":call_id,"output":"ok"},
                {"type":"reasoning","id":"rs_old","encrypted_content":"fixture"}]});
        let borrowed = original
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let (bytes, max, effort) = body(borrowed, "gpt-4.1", false, true, &["gpt-4.1"]).unwrap();
        assert_eq!(max, None);
        let wire: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(wire["instructions"], "Use JSON.\n\nKeep the format.");
        assert_eq!(wire["input"][0]["role"], "developer");
        let id = wire["input"][1]["call_id"].as_str().unwrap();
        assert!(id.starts_with("fc_") && id.len() == 64);
        assert_eq!(wire["input"][2]["call_id"], id);
        assert_eq!(wire["input"][1]["name"], "lookup");
        assert!(wire["input"][1].get("id").is_none());
        assert!(wire["input"][3].get("id").is_none());
        assert_eq!(wire["input"][3]["summary"], json!([]));
        assert_eq!(wire["tools"][0]["name"], "lookup");
        assert_eq!(wire["tools"][0]["strict"], false);
        assert_eq!(
            wire["tool_choice"],
            json!({"type":"function","name":"lookup"})
        );
        assert_eq!(wire["reasoning"]["effort"], "none");
        assert_eq!(effort, None);
        assert_eq!(wire["include"], json!(["reasoning.encrypted_content"]));
        assert_eq!(wire["store"], false);
        assert_eq!(wire["stream"], true);
        assert!(wire.get("temperature").is_none() && wire.get("max_output_tokens").is_none());
        assert_eq!(original["input"][0]["role"], "system");
        assert_eq!(original["input"][1]["call_id"], call_id);
    }

    #[test]
    fn astra_usage_uses_the_rewritten_minimal_effort() {
        let raw = json!({"model":"gpt-6-astra","input":"text","reasoning":{"effort":"minimal"}});
        let fields = raw
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let (bytes, _, effective) = body(
            fields,
            "requested",
            false,
            true,
            &["gpt-6-astra", "requested-high"],
        )
        .unwrap();
        let sent: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(sent["reasoning"]["effort"], "low");
        assert_eq!(effective, Some("low"));
        assert_eq!(raw["reasoning"]["effort"], "minimal");
    }

    #[test]
    fn legacy_functions_and_reasoning_include_share_the_native_shape() {
        let fields = json!({"model":"gpt-4.1","input":"text","functions":[{"name":"read","parameters":{"type":"object"}}],
            "function_call":{"name":"read"},"reasoning":{"effort":"low"},"include":["message.output_text.logprobs"]});
        let transform = |v: &Value| {
            let fields = v
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.as_str(), v))
                .collect();
            let (bytes, _, _) = body(fields, "gpt-4.1", false, true, &["gpt-4.1"]).unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        };
        let doc = transform(&fields);
        assert_eq!(doc["tools"][0]["parameters"], json!({"type":"object"}));
        assert_eq!(doc["tool_choice"], json!({"type":"function","name":"read"}));
        assert!(doc.get("functions").is_none() && doc.get("function_call").is_none());
        assert_eq!(
            doc["include"],
            json!([
                "message.output_text.logprobs",
                "reasoning.encrypted_content"
            ])
        );
        let mut missing = fields;
        missing["function_call"]["name"] = json!("other");
        missing["include"] = doc["include"].clone();
        let doc = transform(&missing);
        assert_eq!(doc["tool_choice"], "auto");
        assert_eq!(doc["include"], missing["include"]);
    }

    #[test]
    fn compact_and_legacy_output_limits_follow_the_outgoing_body() {
        for (legacy, native, normalize, cap) in [
            (Some(7), None, true, Some(7)),
            (Some(7), Some(3), true, None),
            (None, Some(3), true, None),
            (Some(7), None, false, None),
        ] {
            let mut original = json!({"model":"gpt-4.1-mini","input":"hello","store":true,"stream":true,"reasoning":{"effort":"low"}});
            if let Some(n) = legacy {
                original["max_tokens"] = json!(n);
            }
            if let Some(n) = native {
                original["max_output_tokens"] = json!(n);
            }
            let borrowed = original
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.as_str(), v))
                .collect();
            let (bytes, max, _) =
                body(borrowed, "gpt-4.1-mini", true, normalize, &["gpt-4.1-mini"]).unwrap();
            assert_eq!(max, cap);
            let wire: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(wire["max_output_tokens"].as_u64(), cap);
            assert_eq!(
                wire.get("max_tokens").is_some(),
                legacy.is_some() && !normalize
            );
            assert!(
                wire.get("stream").is_none()
                    && wire.get("store").is_none()
                    && wire.get("include").is_none()
            );
            assert_eq!(wire["input"][0]["content"], "hello");
            assert_eq!(
                wire["instructions"],
                codex_instructions("gpt-4.1-mini").trim()
            );
        }
    }
}
