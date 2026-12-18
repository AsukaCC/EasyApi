//! Convert Messages history and local tool declarations for Claude models on the Gemini wire.
use super::super::{Error, Result, cache_control, invalid, text_block};
use crate::accounts::dispatch::{OAuthMessages, gemini};
use rand::Rng;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

fn tool_spec(tool: &Value) -> &Value {
    if tool["type"] == "custom" {
        &tool["custom"]
    } else {
        tool
    }
}

fn search_tool(tool: &Value) -> bool {
    let kind = tool["type"].as_str().unwrap_or_default();
    kind.starts_with("web_search")
        || kind == "google_search"
        || matches!(
            tool["name"].as_str().map(str::trim),
            Some("web_search" | "google_search" | "web_search_20250305")
        )
}

pub(in crate::personal_keys::gateway::messages) fn supports_tool(tool: &Value) -> bool {
    if !tool.get("cache_control").is_none_or(cache_control) {
        return false;
    }
    if search_tool(tool) {
        return true;
    }
    let spec = tool_spec(tool);
    tool["name"].as_str().is_some_and(|s| !s.trim().is_empty())
        && tool.get("type").is_none_or(|v| v == "custom" || v == "")
        && (spec["input_schema"].is_object()
            || (tool["type"] != "custom" && spec["input_schema"].is_null()))
        && spec.get("description").is_none_or(Value::is_string)
}

fn inline_image(block: &Value) -> bool {
    super::super::image_block(block) && block["source"]["type"] == "base64"
}

pub(in crate::personal_keys::gateway::messages) fn tool_attachment(block: &Value) -> bool {
    inline_image(block)
        || (block["type"] == "document"
            && block["source"]["type"] == "base64"
            && super::super::pdf_block(block)
            && block.get("cache_control").is_none_or(cache_control))
}

fn valid_signature(block: &Value) -> Option<&str> {
    block["signature"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && *s != "skip_thought_signature_validator")
}

fn supported_block(role: &str, block: &Value) -> bool {
    if !block.get("cache_control").is_none_or(cache_control) {
        return false;
    }
    match (role, block["type"].as_str()) {
        (_, Some("text")) => text_block(block),
        ("user", Some("image")) => inline_image(block),
        ("assistant", Some("thinking")) => {
            block["thinking"].is_string()
                && block
                    .get("signature")
                    .is_none_or(|v| v.is_string() || v.is_null())
        }
        ("assistant", Some("tool_use")) => {
            block["id"].as_str().is_some_and(|s| !s.is_empty())
                && block["name"].as_str().is_some_and(|s| !s.trim().is_empty())
                && block["input"].is_object()
                && block
                    .get("signature")
                    .is_none_or(|v| v.is_string() || v.is_null())
        }
        ("user", Some("tool_result")) => {
            block["tool_use_id"].as_str().is_some_and(|s| !s.is_empty())
                && block.get("content").is_none_or(|v| {
                    v.is_string()
                        || v.as_array().is_some_and(|items| {
                            items
                                .iter()
                                .all(|item| text_block(item) || tool_attachment(item))
                        })
                })
        }
        _ => false,
    }
}

pub(in crate::personal_keys::gateway) fn mode(
    body: &Map<String, Value>,
) -> Option<gemini::MessagesMode> {
    if !supports(body) {
        return None;
    }
    let search = body
        .get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| tools.iter().any(search_tool));
    Some(if search {
        gemini::MessagesMode::WebSearch
    } else {
        gemini::MessagesMode::Agent
    })
}

fn supports(body: &Map<String, Value>) -> bool {
    body.get("stream").is_none_or(Value::is_boolean)
        && body.keys().all(|k| {
            matches!(
                k.as_str(),
                "messages"
                    | "model"
                    | "max_tokens"
                    | "system"
                    | "stream"
                    | "temperature"
                    | "top_p"
                    | "top_k"
                    | "tools"
                    | "tool_choice"
                    | "metadata"
                    | "thinking"
                    | "output_config"
                    | "cache_control"
            )
        })
        && body.get("cache_control").is_none_or(cache_control)
        && body.get("output_config").is_none_or(|v| {
            v.as_object().is_some_and(|m| {
                m.keys().all(|key| key == "effort") && m.get("effort").is_none_or(Value::is_string)
            })
        })
        && body.get("thinking").is_none_or(|v| {
            v.as_object().is_some_and(|obj| {
                matches!(
                    v["type"].as_str(),
                    Some("enabled" | "disabled" | "adaptive")
                ) && obj
                    .keys()
                    .all(|k| matches!(k.as_str(), "type" | "budget_tokens"))
                    && obj
                        .get("budget_tokens")
                        .is_none_or(|b| b.as_i64().is_some())
            })
        })
        && body.get("tool_choice").is_none_or(|choice| {
            choice
                .as_object()
                .is_some_and(|m| m.len() == 1 && choice["type"] == "auto")
        })
        && body.get("metadata").is_none_or(|v| {
            v.as_object().is_some_and(|m| {
                m.keys().all(|k| k == "user_id") && m.get("user_id").is_none_or(Value::is_string)
            })
        })
        && body.get("tools").is_none_or(|v| {
            v.as_array()
                .is_some_and(|tools| tools.iter().all(supports_tool))
        })
        && body.get("system").is_none_or(|v| {
            v.is_string()
                || v.as_array()
                    .is_some_and(|parts| parts.iter().all(text_block))
        })
        && body
            .get("messages")
            .and_then(Value::as_array)
            .is_some_and(|messages| {
                !messages.is_empty()
                    && messages.iter().all(|m| {
                        let Some(role @ ("user" | "assistant" | "system")) = m["role"].as_str()
                        else {
                            return false;
                        };
                        let content = &m["content"];
                        content.is_string()
                            || content.as_array().is_some_and(|parts| {
                                !parts.is_empty() && parts.iter().all(|b| supported_block(role, b))
                            })
                    })
            })
}

fn media_part(block: &Value) -> Value {
    let source = &block["source"];
    json!({"inlineData":{"mimeType":source["media_type"],"data":source["data"]}})
}

fn result_text(block: &Value) -> String {
    let content = &block["content"];
    let result = if let Some(text) = content.as_str() {
        text.to_owned()
    } else {
        content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    if !result.trim().is_empty() {
        result
    } else if block["is_error"] == true {
        "Tool execution failed with no output.".into()
    } else {
        "Command executed successfully.".into()
    }
}

fn history_parts<'a>(
    content: &'a Value,
    names: &mut HashMap<&'a str, &'a str>,
) -> Result<Vec<Value>> {
    if let Some(text) = content.as_str() {
        let trimmed = text.trim();
        return Ok(if trimmed.is_empty() || text == "(no content)" {
            Vec::new()
        } else {
            vec![json!({"text":trimmed})]
        });
    }
    let mut parts = Vec::new();
    // The selected Claude models accept tool media as siblings after all function responses.
    let mut media = Vec::new();
    let mut responses = Vec::new();
    for block in content.as_array().ok_or_else(invalid)? {
        let part = match block["type"].as_str() {
            Some("text") => {
                let text = block["text"].as_str().ok_or_else(invalid)?;
                if text.trim().is_empty() || text == "(no content)" {
                    continue;
                }
                json!({"text":text})
            }
            Some("thinking") => {
                if let Some(signature) = valid_signature(block) {
                    json!({"thought":true,"text":block["thinking"],"thoughtSignature":signature})
                } else {
                    let text = block["thinking"].as_str().ok_or_else(invalid)?;
                    if text.trim().is_empty() {
                        continue;
                    }
                    json!({"text":text})
                }
            }
            Some("image") => media_part(block),
            Some("tool_use") => {
                let id = block["id"].as_str().ok_or_else(invalid)?;
                let name = block["name"].as_str().ok_or_else(invalid)?;
                names.insert(id, name);
                let mut part = json!({"functionCall":{"id":id,"name":name,"args":block["input"]}});
                if let Some(sig) = valid_signature(block) {
                    part["thoughtSignature"] = sig.into();
                }
                part
            }
            Some("tool_result") => {
                let id = block["tool_use_id"].as_str().ok_or_else(invalid)?;
                let name = block["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or_else(|| names.get(id).copied())
                    .unwrap_or(id);
                media.extend(
                    block["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|b| matches!(b["type"].as_str(), Some("image" | "document")))
                        .map(media_part),
                );
                json!({"functionResponse":{"id":id,"name":name,"response":{"result":result_text(block)}}})
            }
            _ => return Err(invalid()),
        };
        if part.get("functionResponse").is_some() {
            responses.push(part);
        } else {
            parts.push(part);
        }
    }
    responses.extend(parts);
    responses.extend(media);
    Ok(responses)
}

fn thinking_budget(body: &Map<String, Value>, model: &str) -> Option<i64> {
    let thinking = body.get("thinking")?;
    let kind = thinking["type"].as_str()?;
    if !matches!(kind, "adaptive" | "enabled") {
        return None;
    }
    // A history copied from another client may have lost its provider signature.
    // Such blocks travel as ordinary text. Use the same budget decision for admission and sending.
    if body
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .any(|b| b["type"] == "thinking" && valid_signature(b).is_none())
    {
        return None;
    }
    if kind == "adaptive"
        && ["claude-opus-4-6", "claude-opus-4-7", "claude-opus-4-8"]
            .iter()
            .any(|prefix| model.starts_with(prefix))
    {
        return Some(24576);
    }
    let budget = thinking["budget_tokens"]
        .as_i64()
        .filter(|n| *n > 0)
        .unwrap_or(-1);
    Some(if model == gemini::SEARCH_MODEL {
        budget.min(24576)
    } else {
        budget
    })
}

pub(in crate::personal_keys::gateway::messages) fn output_limit(
    body: &Map<String, Value>,
    model: &str,
    requested: u64,
) -> u64 {
    let budget = thinking_budget(body, model).and_then(|b| u64::try_from(b).ok());
    let adjusted = match budget {
        Some(n) if n >= requested => n.saturating_add(1000),
        _ => requested,
    };
    adjusted.min(if model == gemini::SEARCH_MODEL {
        65000
    } else {
        64000
    })
}

fn session_id(body: &Map<String, Value>, contents: &[Value]) -> String {
    if let Some(id) = body
        .get("metadata")
        .and_then(|m| m["user_id"].as_str())
        .filter(|s| !s.is_empty())
    {
        return id.to_owned();
    }
    let first_text = contents
        .iter()
        .filter(|c| c["role"] == "user")
        .find_map(|c| c["parts"][0]["text"].as_str().filter(|s| !s.is_empty()));
    let number = if let Some(text) = first_text {
        let digest = Sha256::digest(text.as_bytes());
        u64::from_be_bytes(digest[..8].try_into().expect("SHA-256 prefix")) & i64::MAX as u64
    } else {
        rand::thread_rng().gen_range(0..9_000_000_000_000_000_000u64)
    };
    format!("-{number}")
}

// Keep the standing prompt cacheable. Mid-conversation notices must never split
// a tool call from the corresponding function response.
fn history(body: &Map<String, Value>) -> Result<(Vec<Value>, Vec<Value>)> {
    let mut names = HashMap::new();
    let mut contents: Vec<Value> = Vec::new();
    let mut system_parts = Vec::new();
    if let Some(system) = body.get("system") {
        if let Some(s) = system.as_str() {
            if !s.trim().is_empty() {
                system_parts.push(json!({"text":s}));
            }
        } else if let Some(parts) = system.as_array() {
            system_parts.extend(
                parts
                    .iter()
                    .filter_map(|part| part["text"].as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| json!({"text":s})),
            );
        }
    }
    let mut pending = Vec::new();
    let mut seen_model = false;
    for message in body["messages"].as_array().ok_or_else(invalid)? {
        let mut parts = history_parts(&message["content"], &mut names)?;
        if message["role"] == "system" {
            for part in &mut parts {
                if part["thought"] != true
                    && let Some(text) = part["text"].as_str()
                {
                    part["text"] = if seen_model {
                        format!("<system-reminder>\n{}\n</system-reminder>", text.trim())
                    } else {
                        text.trim().to_owned()
                    }
                    .into();
                }
            }
            if !seen_model {
                system_parts.extend(parts);
            } else if pending.is_empty()
                && let Some(last) = contents.last_mut().filter(|v| v["role"] == "user")
            {
                last["parts"]
                    .as_array_mut()
                    .ok_or_else(invalid)?
                    .extend(parts);
            } else {
                pending.extend(parts);
            }
            continue;
        }
        let role = if message["role"] == "assistant" {
            seen_model = true;
            if !pending.is_empty() {
                contents.push(json!({"role":"user","parts":std::mem::take(&mut pending)}));
            }
            "model"
        } else {
            parts.append(&mut pending);
            "user"
        };
        if !parts.is_empty() {
            contents.push(json!({"role":role,"parts":parts}));
        }
    }
    if !pending.is_empty() {
        contents.push(json!({"role":"user","parts":pending}));
    }
    Ok((contents, system_parts))
}

pub(in crate::personal_keys::gateway::messages) fn request(
    oauth: &OAuthMessages,
    body: &Map<String, Value>,
    limit: usize,
    max: u64,
) -> Result<Value> {
    let mut config = json!({
        "maxOutputTokens":max, "stopSequences":["<|user|>","<|endoftext|>","<|end_of_turn|>","\n\nHuman:"]
    });
    if let Some(budget) =
        thinking_budget(body, oauth.envelope["model"].as_str().ok_or_else(invalid)?)
    {
        config["thinkingConfig"] = json!({"includeThoughts":true,"thinkingBudget":budget});
    }
    for (source, target) in [
        ("temperature", "temperature"),
        ("top_p", "topP"),
        ("top_k", "topK"),
    ] {
        if let Some(value) = body.get(source) {
            config[target] = value.clone();
        }
    }
    let (contents, system_parts) = history(body)?;
    let session = session_id(body, &contents);
    let mut request = json!({
        "sessionId":session, "contents":contents,"generationConfig":config,
        "toolConfig":{"functionCallingConfig":{"mode":"VALIDATED"}}
    });
    if !system_parts.is_empty() {
        request["systemInstruction"] = json!({"role":"user","parts":system_parts});
    }
    if let Some(tools) = body
        .get("tools")
        .and_then(Value::as_array)
        .filter(|t| !t.is_empty())
    {
        let mut declarations = Vec::with_capacity(tools.len());
        for tool in tools.iter().filter(|tool| !search_tool(tool)) {
            let spec = tool_spec(tool);
            let mut declaration = json!({"name":tool["name"],"parameters":spec["input_schema"]});
            if declaration["parameters"].is_null() {
                declaration["parameters"] = json!({"type":"object","properties":{}});
            }
            if let Some(desc) = spec["description"].as_str().filter(|s| !s.is_empty()) {
                declaration["description"] = desc.into();
            }
            declarations.push(declaration);
        }
        let mut entries = Vec::new();
        if !declarations.is_empty() {
            entries.push(json!({"functionDeclarations":declarations}));
        }
        if oauth.envelope["requestType"] == "web_search" {
            if !entries.is_empty() {
                request["toolConfig"]["includeServerSideToolInvocations"] = true.into();
            }
            entries.push(
                json!({"googleSearch":{"enhancedContent":{"imageSearch":{"maxResultCount":5}}}}),
            );
        }
        request["tools"] = entries.into();
        gemini::normalize_request_schema(&mut request, limit)
            .map_err(|_| Error::new(400, "invalid_request_error", "Invalid tool schema"))?;
    }
    let mut wire = oauth.envelope.clone();
    wire["request"] = request;
    Ok(wire)
}

#[test]
fn antigravity_notices_preserve_prefix_and_function_pairs() {
    let mut body = json!({"system":"base","messages":[
        {"role":"system","content":[{"type":"text","text":"  standing  "}]},
        {"role":"user","content":"start"},
        {"role":"assistant","content":[{"type":"tool_use","name":"lookup","id":"1","input":{}}]},
        {"role":"system","content":"  pending  "},
        {"role":"user","content":[{"type":"text","text":"next"},{"type":"tool_result","tool_use_id":"1","content":"done"}]},
        {"role":"system","content":[{"type":"text","text":" followup "}]},
        {"role":"assistant","content":"finished"},
        {"role":"system","content":"last"}]});
    let (turns, system) = history(body.as_object().unwrap()).ok().unwrap();
    assert_eq!(
        system,
        json!([{"text":"base"},{"text":"standing"}])
            .as_array()
            .unwrap()
            .clone()
    );
    assert_eq!(turns.len(), 5);
    let parts = &turns[2]["parts"];
    assert_eq!(parts[0]["functionResponse"]["name"], "lookup");
    assert_eq!(parts[1]["text"], "next");
    assert_eq!(
        parts[2]["text"],
        "<system-reminder>\npending\n</system-reminder>"
    );
    assert_eq!(
        parts[3]["text"],
        "<system-reminder>\nfollowup\n</system-reminder>"
    );
    assert_eq!(turns[4]["role"], "user");
    body["messages"][5]["content"] = "followup".into();
    assert_eq!(
        history(body.as_object().unwrap()).ok().unwrap(),
        (turns, system)
    );
}
