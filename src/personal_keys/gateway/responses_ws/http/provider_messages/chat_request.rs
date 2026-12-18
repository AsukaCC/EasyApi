use super::*;

pub(super) fn blocks(content: &Value) -> &[Value] {
    content.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn joined(content: &Value, kind: &str, separator: &str) -> String {
    blocks(content)
        .iter()
        .filter(|v| v["type"] == kind)
        .filter_map(|v| v[kind].as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

pub(super) fn system_parts(system: &Value) -> Vec<&str> {
    let billing = |s: &&str| !s.is_empty() && !s.starts_with("x-anthropic-billing-header: ");
    if let Some(s) = system.as_str() {
        return Some(s).filter(billing).into_iter().collect();
    }
    blocks(system)
        .iter()
        .filter(|v| v["type"] == "text")
        .filter_map(|v| v["text"].as_str())
        .filter(billing)
        .collect()
}

pub(super) fn image_url(block: &Value) -> Option<String> {
    if block["type"] != "image" {
        return None;
    }
    let source = &block["source"];
    if source["type"] == "url" {
        return source["url"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
    }
    let data = source["data"].as_str().filter(|s| !s.is_empty())?;
    let mime = source["media_type"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("image/png");
    Some(format!("data:{mime};base64,{data}"))
}
fn image(block: &Value) -> Option<Value> {
    image_url(block).map(|url| json!({"type":"image_url","image_url":{"url":url}}))
}

fn user(content: &Value, messages: &mut Vec<Value>) {
    let mut parts = Vec::new();
    let mut images = Vec::new();
    for b in blocks(content) {
        match b["type"].as_str() {
            Some("tool_result") => {
                let result = &b["content"];
                let text = result
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| joined(result, "text", "\n\n"));
                messages.push(json!({"role":"tool","tool_call_id":b["tool_use_id"],"content":if text.is_empty(){"(empty)"}else{&text}}));
                images.extend(blocks(result).iter().filter_map(image));
            }
            Some("text") if b["text"].as_str().is_some_and(|s| !s.is_empty()) => {
                parts.push(json!({"type":"text","text":b["text"]}))
            }
            Some("image") => parts.extend(image(b)),
            _ => (),
        }
    }
    parts.extend(images);
    if parts.iter().any(|b| b["type"] == "image_url") {
        messages.push(json!({"role":"user","content":parts}));
    } else if !parts.is_empty() {
        messages.push(json!({"role":"user","content":joined(content,"text","\n\n")}));
    }
}

fn history(src: &Map<String, Value>) -> Result<Vec<Value>> {
    let mut turns = Vec::new();
    if let Some(system) = src
        .get("system")
        .map(|system| system_parts(system).join("\n\n"))
        .filter(|s| !s.is_empty())
    {
        turns.push(json!({"role":"system","content":system}));
    }
    for message in src["messages"]
        .as_array()
        .ok_or_else(|| invalid("messages must be an array"))?
    {
        let content = &message["content"];
        if content.is_string() {
            turns.push(message.clone());
        } else if message["role"] == "user" {
            user(content, &mut turns);
        } else {
            let mut assistant = json!({"role":"assistant"});
            let text = joined(content, "text", "\n\n");
            if !text.is_empty() {
                assistant["content"] = text.into();
            }
            let calls:Vec<_>=blocks(content).iter().filter(|b|b["type"]=="tool_use").map(|b|
                json!({"type":"function","id":b["id"],"function":{"name":b["name"],"arguments":b["input"].to_string()}})
            ).collect();
            if !calls.is_empty() {
                assistant["tool_calls"] = calls.into();
                let reasoning = joined(content, "thinking", "\n");
                if !reasoning.is_empty() {
                    assistant["reasoning_content"] = reasoning.into();
                }
            }
            turns.push(assistant);
        }
    }
    Ok(response_input::pair_tool_replies(turns))
}

fn functions(src: &Map<String, Value>) -> Vec<Value> {
    src.get("tools")
        .into_iter()
        .flat_map(blocks)
        .map(|t| json!({"type":"function","function":function(t)}))
        .collect()
}
pub(super) fn function(tool: &Value) -> Value {
    let mut schema = tool["input_schema"].clone();
    if schema["type"] == "object" && schema.get("properties").is_none() {
        schema["properties"] = json!({});
    }
    let mut f = json!({"name":tool["name"],"parameters":schema,"strict":false});
    if let Some(s) = tool["description"].as_str().filter(|s| !s.is_empty()) {
        f["description"] = s.into();
    }
    f
}

pub(super) fn reasoning_model(model: &str) -> bool {
    let input = model.trim().to_ascii_lowercase();
    let generation = input.strip_prefix("gpt-").and_then(|s| {
        s.split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<u32>()
            .ok()
    });
    generation.is_some_and(|g| g >= 5)
}

pub(in super::super) fn to_chat(
    account: &Account,
    source: &Map<String, Value>,
    headers: &HeaderMap,
    floor: u64,
) -> Result<Map<String, Value>> {
    let mut body = source.clone();
    // Hosted web search has no Chat equivalent. Its declaration produces no upstream call.
    if let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) {
        tools.retain(|t| {
            !t["type"]
                .as_str()
                .is_some_and(|s| s.starts_with("web_search"))
        });
    }
    let max = messages::validate_payload(
        &body,
        headers,
        model_limits(account)?,
        messages::PayloadPolicy::Messages {
            direct_oauth: false,
            vertex: false,
            between_tools: false,
        },
        false,
    )?
    .max(floor);
    let mut effort = body
        .get("output_config")
        .and_then(|v| v["effort"].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("medium");
    if effort == "max"
        && crate::personal_keys::gateway::responses_ws::effort::legacy_max(&account.model)
    {
        effort = "xhigh";
    }
    if account.model.to_ascii_lowercase().starts_with("glm-") {
        effort = match effort
            .trim()
            .to_ascii_lowercase()
            .replace(['-', '_', ' '], "")
            .as_str()
        {
            "low" if account.model.eq_ignore_ascii_case("glm-5.3") => "low",
            "low" | "medium" | "high" => "high",
            "xhigh" | "extrahigh" | "max" | "ultracode" => "max",
            _ => effort,
        };
    }
    let mut out = json!({"model":account.model,"messages":history(&body)?,"parallel_tool_calls":true,"max_completion_tokens":max,"reasoning_effort":effort});
    if body.get("stream") == Some(&Value::Bool(true)) {
        out["stream"] = true.into();
    }
    if !reasoning_model(body["model"].as_str().unwrap_or_default())
        && crate::accounts::model_names::gpt62_or_63_profile(&account.model).is_none()
        && !account.model.starts_with("gpt-6.1-sol")
    {
        for k in ["temperature", "top_p"] {
            if let Some(v) = body.get(k) {
                out[k] = v.clone();
            }
        }
    }
    let tools = functions(&body);
    if !tools.is_empty() {
        if let Some(choice) = body.get("tool_choice") {
            let value = match choice["type"].as_str() {
                Some("auto" | "none") => Some(choice["type"].clone()),
                Some("any") => Some(json!("required")),
                Some("tool")
                    if tools
                        .iter()
                        .any(|t| t["function"]["name"] == choice["name"]) =>
                {
                    Some(json!({"type":"function","function":{"name":choice["name"]}}))
                }
                _ => None,
            };
            if let Some(v) = value {
                out["tool_choice"] = v;
            }
        }
        out["tools"] = tools.into();
    }
    let Value::Object(fields) = out else {
        unreachable!("Chat request")
    };
    Ok(fields)
}

#[test]
fn image_sources_survive_user_and_tool_history_in_both_protocols() {
    let url = "https://example.test/screen.png?size=2&mode=view";
    for (source, expected) in [
        (json!({"type":"url","url":url}), url),
        (
            json!({"type":"base64","media_type":"image/png","data":"YQ=="}),
            "data:image/png;base64,YQ==",
        ),
    ] {
        let image = json!({"type":"image","source":source});
        for b in [
            image.clone(),
            json!({"type":"tool_result","tool_use_id":"a","content":[image]}),
        ] {
            let body = json!({"messages":[{"role":"user","content":[b]}]});
            let mut turns = vec![];
            user(&body["messages"][0]["content"], &mut turns);
            assert_eq!(
                turns.last().unwrap()["content"][0]["image_url"]["url"],
                expected
            );
            let response = super::responses_request::history(body.as_object().unwrap(), 0);
            assert_eq!(
                response.last().unwrap()["content"][0]["image_url"],
                expected
            );
        }
    }
}
