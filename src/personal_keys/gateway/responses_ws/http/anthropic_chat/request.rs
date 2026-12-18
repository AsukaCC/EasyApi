use super::*;
use std::collections::HashMap;

fn call_id(item: &Value) -> String {
    let id = item["call_id"].as_str().unwrap_or_default();
    let bare = id.strip_prefix("fc_").unwrap_or(id);
    if bare.starts_with("call_") || bare.starts_with("toolu_") {
        bare.to_owned()
    } else {
        format!("toolu_{id}")
    }
}

fn blocks(v: Value) -> Vec<Value> {
    match v {
        Value::String(s) => vec![json!({"type":"text","text":s})],
        Value::Array(v) => v,
        _ => Vec::new(),
    }
}

fn append(turns: &mut Vec<Value>, role: &str, content: Value) {
    if let Some(previous) = turns.last_mut().filter(|p| p["role"] == role) {
        if !previous["content"].is_array() {
            previous["content"] = blocks(previous["content"].take()).into();
        }
        previous["content"]
            .as_array_mut()
            .unwrap()
            .extend(blocks(content));
    } else {
        turns.push(json!({"role":role,"content":content}));
    }
}

fn history(src: &Value) -> Result<(Vec<String>, Vec<Value>)> {
    let mut system = Vec::new();
    if let Some(s) = src["instructions"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        system.push(s.to_owned());
    }
    let mut turns = Vec::new();
    if src["input"].is_string() {
        append(&mut turns, "user", src["input"].clone());
        return Ok((system, turns));
    }
    let mut replies = HashMap::new();
    for item in src["input"]
        .as_array()
        .ok_or_else(|| invalid("Invalid Responses input"))?
    {
        let content = &item["content"];
        let text_parts = || {
            content
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["text"].as_str())
                .filter(|s| !s.is_empty())
        };
        match (item["type"].as_str(), item["role"].as_str()) {
            (_, Some("system" | "developer")) => {
                let s = content
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| text_parts().collect::<Vec<_>>().join("\n\n"));
                if !s.is_empty() {
                    system.push(s);
                }
            }
            (Some("function_call"), _) => {
                let args = item["arguments"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("{}");
                let input: Value =
                    serde_json::from_str(args).map_err(|_| invalid("Invalid tool arguments"))?;
                append(
                    &mut turns,
                    "assistant",
                    json!([{"type":"tool_use","id":call_id(item),"name":item["name"],"input":input}]),
                );
            }
            (Some("function_call_output"), _) => {
                let id = call_id(item);
                replies.insert(id.clone(),json!({"type":"tool_result","tool_use_id":id,"content":item["output"].as_str().filter(|s|!s.is_empty()).unwrap_or("(empty)")}));
                // Retain the boundary between sequential assistant tool turns.
                append(&mut turns, "user", json!([]));
            }
            (_, Some(role @ ("user" | "assistant"))) => {
                let parts: Vec<_> = if let Some(s) = content.as_str() {
                    vec![s]
                } else {
                    text_parts().collect()
                };
                if parts.is_empty()
                    || parts
                        .iter()
                        .all(|s| s.is_empty() || role == "assistant" && s.trim().is_empty())
                {
                    continue;
                }
                let value = if role == "user" && content.is_string() {
                    content.clone()
                } else {
                    parts
                        .into_iter()
                        .map(|s| json!({"type":"text","text":s}))
                        .collect()
                };
                append(&mut turns, role, value);
            }
            _ => (),
        }
    }
    let mut paired = Vec::new();
    for mut turn in turns {
        let role = turn["role"].as_str().unwrap().to_owned();
        let content = turn["content"].take();
        if role == "assistant" {
            let mut text = Vec::new();
            let mut calls = Vec::new();
            let mut answers = Vec::new();
            for b in blocks(content) {
                if b["type"] != "tool_use" {
                    text.push(b);
                } else if let Some(answer) = b["id"].as_str().and_then(|id| replies.get(id)) {
                    calls.push(b);
                    answers.push(answer.clone());
                }
            }
            text.extend(calls);
            if !text.is_empty() {
                append(&mut paired, "assistant", text.into());
            }
            if !answers.is_empty() {
                append(&mut paired, "user", answers.into());
            }
        } else if !content.as_array().is_some_and(Vec::is_empty) {
            append(&mut paired, &role, content);
        }
    }
    Ok((system, paired))
}

pub(in super::super) fn body(src: &Value) -> Result<Value> {
    let (system, messages) = history(src)?;
    let mut wire = json!({"model":src["model"],"stream":true,"max_tokens":src["max_output_tokens"].as_u64().unwrap_or(8192),"messages":messages});
    if !system.is_empty() {
        wire["system"] = system.join("\n\n").into();
    }
    for key in ["temperature", "top_p"] {
        if let Some(v) = src.get(key) {
            wire[key] = v.clone();
        }
    }
    if let Some(e) = src["reasoning"]["effort"]
        .as_str()
        .filter(|e| !e.is_empty())
    {
        let effort = if e == "xhigh" { "max" } else { e };
        wire["output_config"] = json!({"effort":effort});
        if effort != "low" {
            let budget = match effort {
                "medium" => 4096,
                "max" => 32768,
                _ => 10240u64,
            };
            wire["thinking"] = json!({"type":"enabled","budget_tokens":budget});
            if wire["max_tokens"].as_u64().is_some_and(|n| n <= budget) {
                wire["max_tokens"] = (budget + 1000).into();
            }
        }
    }
    if let Some(tools) = src["tools"].as_array().filter(|a| !a.is_empty()) {
        let mut converted = Vec::with_capacity(tools.len());
        for t in tools {
            let mut tool = json!({"name":t["name"],"input_schema":schema::input(&t["parameters"])});
            if let Some(v) = t.get("description") {
                tool["description"] = v.clone();
            }
            converted.push(tool);
        }
        wire["tools"] = converted.into();
    }
    if let Some(choice) = src.get("tool_choice") {
        wire["tool_choice"] = match choice.as_str() {
            Some("required") => json!({"type":"any"}),
            Some("auto" | "none") => json!({"type":choice}),
            _ if choice["type"] == "function" => {
                json!({"type":"tool","name":choice.get("name").unwrap_or(&choice["function"]["name"])})
            }
            _ => choice.clone(),
        };
    }
    Ok(wire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_budget_only_raises_insufficient_output_limits() {
        for (effort, max, expected) in [
            ("high", None, 11240),
            ("xhigh", Some(32768), 33768),
            ("medium", Some(4097), 4097),
            ("low", Some(50), 50),
        ] {
            let v=body(&json!({"input":[{"role":"user","content":"hello"}],"reasoning":{"effort":effort},"max_output_tokens":max})).ok().unwrap();
            assert_eq!(v["max_tokens"], expected);
        }
    }
    #[test]
    fn tool_results_follow_calls_in_call_order_across_developer_notes() {
        let body = body(&json!({"input":[
            {"type":"function_call","call_id":"fc_toolu_a","name":"lookup","arguments":"{}"},
            {"type":"function_call","call_id":"b","name":"lookup"},
            {"type":"function_call","call_id":"unanswered","name":"lookup"},
            {"role":"developer","content":"brief"},
            {"type":"function_call_output","call_id":"b","output":"B"},
            {"type":"function_call_output","call_id":"fc_toolu_a","output":"A"},
            {"type":"function_call_output","call_id":"unused","output":"orphan"},
            {"role":"user","content":"next"}]}))
        .ok()
        .unwrap();
        assert_eq!(body["system"], "brief");
        let turns = body["messages"].as_array().unwrap();
        assert_eq!(turns.len(), 2);
        let calls = turns[0]["content"].as_array().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["id"], "toolu_a");
        assert_eq!(calls[1]["id"], "toolu_b");
        assert_eq!(
            turns[1]["content"],
            json!([
            {"type":"tool_result","tool_use_id":"toolu_a","content":"A"},
            {"type":"tool_result","tool_use_id":"toolu_b","content":"B"},
            {"type":"text","text":"next"}])
        );
    }
}
