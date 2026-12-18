use super::super::{Result, invalid};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn content(v: &Value) -> Value {
    if !v.is_array() {
        return string(v).into();
    }
    let parts: Vec<_> = array(v)
        .iter()
        .filter_map(|part| {
            let mut result = match part["type"].as_str() {
                Some("text")
                    if !string(&part["text"]).is_empty()
                        || part.get("prompt_cache_breakpoint").is_some() =>
                {
                    let mut result = json!({"type":"input_text"});
                    if !string(&part["text"]).is_empty() {
                        result["text"] = part["text"].clone();
                    }
                    result
                }
                Some("image_url") => {
                    let url = part["image_url"]["url"]
                        .as_str()
                        .filter(|s| !s.is_empty() && !super::super::repair::empty_base64(s))?;
                    json!({"type":"input_image","image_url":url})
                }
                _ => return None,
            };
            if let Some(marker) = part.get("prompt_cache_breakpoint") {
                result["prompt_cache_breakpoint"] = marker.clone();
            }
            Some(result)
        })
        .collect();
    if parts.is_empty() {
        Value::from("")
    } else {
        Value::Array(parts)
    }
}
fn plain(v: &Value, assistant: bool) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    let mut text = String::new();
    for p in array(v) {
        if assistant && matches!(p["type"].as_str(), Some("reasoning" | "thinking")) {
            if let Some(s) = [&p["thinking"], &p["text"]]
                .into_iter()
                .filter_map(Value::as_str)
                .find(|s| !s.is_empty())
            {
                text.push_str("<thinking>");
                text.push_str(s);
                text.push_str("</thinking>");
            }
        } else if assistant || p["type"] == "text" {
            text.push_str(string(&p["text"]));
        }
    }
    text
}

fn function_call(id: &str, f: &Value) -> Value {
    let args = string(&f["arguments"]);
    let mut v = json!({"type":"function_call","arguments":if args.is_empty(){"{}"}else{args}});
    if !id.is_empty() {
        v["call_id"] = id.into();
    }
    if let Some(name) = f["name"].as_str().filter(|s| !s.is_empty()) {
        v["name"] = name.into();
    }
    v
}

fn input(messages: &[Value]) -> Vec<Value> {
    let occupied: HashSet<_> = messages
        .iter()
        .flat_map(|m| {
            m["tool_call_id"].as_str().into_iter().chain(
                array(&m["tool_calls"])
                    .iter()
                    .filter_map(|c| c["id"].as_str()),
            )
        })
        .collect();
    let mut next = 0;
    let mut pending: HashMap<&str, VecDeque<String>> = HashMap::new();
    let mut out = Vec::new();
    for m in messages {
        match string(&m["role"]) {
            role @ ("system" | "developer") => {
                out.push(json!({"type":"message","role":role,"content":content(&m["content"])}))
            }
            "assistant" => {
                let mut text = plain(&m["content"], true);
                if let Some(thinking) = m["reasoning_content"].as_str().filter(|s| !s.is_empty()) {
                    text = format!(
                        "<thinking>{thinking}</thinking>{}{text}",
                        if text.is_empty() { "" } else { "\n" }
                    );
                }
                if !text.is_empty() {
                    out.push(
                        json!({"role":"assistant","content":[{"type":"output_text","text":text}]}),
                    );
                }
                let calls = array(&m["tool_calls"]);
                if calls.is_empty() && m["function_call"].is_object() {
                    let id = loop {
                        next += 1;
                        let id = format!("call_legacy_{next}");
                        if !occupied.contains(id.as_str()) {
                            break id;
                        }
                    };
                    let f = &m["function_call"];
                    out.push(function_call(&id, f));
                    pending.entry(string(&f["name"])).or_default().push_back(id);
                }
                for c in calls {
                    out.push(function_call(string(&c["id"]), &c["function"]));
                }
            }
            role @ ("function" | "tool") => {
                let result = plain(&m["content"], false);
                let name = string(&m["name"]);
                let mut id = string(&m["tool_call_id"]).to_owned();
                if id.is_empty() && role == "function" {
                    id = pending
                        .get_mut(name)
                        .and_then(VecDeque::pop_front)
                        .unwrap_or_else(|| name.into());
                }
                let mut v = json!({"type":"function_call_output","output":if result.is_empty(){"(empty)"}else{&result}});
                if !id.is_empty() {
                    v["call_id"] = id.into();
                }
                out.push(v);
            }
            _ => out.push(json!({"role":"user","content":content(&m["content"])})),
        }
    }
    out
}

pub(in super::super) fn body(
    src: &BTreeMap<&str, &Value>,
    original_model: &str,
    max: Option<u64>,
) -> Result<Value> {
    let get = |field: &str| src.get(field).copied().unwrap_or(&Value::Null);
    let messages = get("messages")
        .as_array()
        .ok_or_else(|| invalid("messages must be an array"))?;
    let mut out = json!({"model":get("model"),"stream":true,"store":false,"input":input(messages),"include":["reasoning.encrypted_content"]});
    for k in [
        "instructions",
        "service_tier",
        "prompt_cache_options",
        "parallel_tool_calls",
    ] {
        if !get(k).is_null() {
            out[k] = get(k).clone();
        }
    }
    if let Some(max) = max {
        out["max_output_tokens"] = max.into();
    }
    let effort = get("reasoning")["effort"]
        .as_str()
        .or_else(|| get("reasoning_effort").as_str())
        .filter(|s| !s.is_empty());
    if let Some(s) = effort {
        out["reasoning"] = json!({"effort":s,"summary":"auto"});
    }
    let name = original_model.trim().to_ascii_lowercase();
    let major = name.strip_prefix("gpt-").and_then(|s| {
        s.split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<u32>()
            .ok()
    });
    if major.is_none_or(|m| m < 5)
        || effort == Some("none")
            && ["gpt-6-sol", "gpt-6-luna"]
                .iter()
                .any(|m| crate::accounts::model_names::family(&name, m))
    {
        for k in ["temperature", "top_p"] {
            if !get(k).is_null() {
                out[k] = get(k).clone();
            }
        }
    }
    let format = get("response_format");
    if !format.is_null() {
        let mut f = format.clone();
        if format["type"] == "json_schema"
            && let Some(schema) = format["json_schema"].as_object()
        {
            let mut schema = schema.clone();
            schema.insert("type".into(), "json_schema".into());
            schema.entry("strict").or_insert(false.into());
            f = Value::Object(schema);
        }
        out["text"] = json!({"format":f});
    }
    let mut tools = Vec::new();
    for f in array(get("tools"))
        .iter()
        .filter(|t| t["type"] == "function")
        .map(|t| &t["function"])
        .chain(array(get("functions")))
    {
        if !f.is_object() {
            continue;
        }
        let mut def = Map::new();
        def.insert("type".into(), "function".into());
        def.insert(
            "strict".into(),
            f["strict"].as_bool().unwrap_or(false).into(),
        );
        for k in ["name", "description", "parameters"] {
            if let Some(v) = f.get(k) {
                def.insert(k.into(), v.clone());
            }
        }
        tools.push(Value::Object(def));
    }
    if !tools.is_empty() {
        out["tools"] = tools.into();
    }
    let choice = get("tool_choice");
    if !choice.is_null() {
        let name = string(&choice["function"]["name"]).trim();
        out["tool_choice"] = if choice["type"] == "function" && !name.is_empty() {
            json!({"type":"function","name":name})
        } else {
            choice.clone()
        };
    } else if !get("function_call").is_null() {
        let f = get("function_call");
        out["tool_choice"] = if f.is_object() {
            json!({"type":"function","name":string(&f["name"])})
        } else {
            f.clone()
        };
    }
    Ok(out)
}

pub(in super::super) fn validate_model(
    src: &BTreeMap<&str, &Value>,
    model: &str,
    raw_chat: bool,
) -> Result<()> {
    use crate::accounts::model_names::{gpt61_profile, gpt62_or_63_profile};
    let Some(base) = gpt62_or_63_profile(model).or_else(|| gpt61_profile(model)) else {
        return Ok(());
    };
    let normalized = model
        .trim()
        .to_lowercase()
        .replace('_', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    let fields = [
        src.get("reasoning").and_then(|v| v["effort"].as_str()),
        src.get("reasoning_effort").and_then(|v| v.as_str()),
        src.get("output_config").and_then(|v| v["effort"].as_str()),
    ];
    let disabled = src
        .get("thinking")
        .and_then(|v| v["type"].as_str())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("disabled"));
    for level in ["minimal", "none"] {
        let explicit = fields
            .iter()
            .flatten()
            .any(|s| s.trim().eq_ignore_ascii_case(level));
        let suffix = normalized.ends_with(&format!("-{level}"));
        if base == "gpt-6.1-terra" && level == "none" {
            continue;
        }
        if explicit || suffix || level == "none" && disabled {
            let allowed = match base {
                "gpt-6.1-terra" => "none, low, medium, high, xhigh or max",
                "gpt-6.1-sol" => "low, medium, high, xhigh, max or ultra",
                _ => "low, medium, high, xhigh or max",
            };
            return Err(invalid(&format!(
                "invalid reasoning effort for {model}: {base} does not support reasoning effort \"{level}\"; use {allowed}"
            )));
        }
    }
    if raw_chat
        && ["tools", "functions"].iter().any(|k| {
            src.get(k)
                .and_then(|v| v.as_array())
                .is_some_and(|items| !items.is_empty())
        })
    {
        return Err(invalid(&format!(
            "{base} requires Responses for tool calls; this account only supports Chat Completions"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_calls_pair_in_order_even_when_a_modern_id_collides() {
        let original = json!({"model":"gpt-4.1","messages":[
            {"role":"assistant","reasoning_content":"plan","content":"check","function_call":{"name":"lookup","arguments":"1"}},
            {"role":"assistant","function_call":{"name":"lookup","arguments":"2"}},
            {"role":"function","name":"lookup","content":"first"},
            {"role":"assistant","tool_calls":[{"id":"call_legacy_1","function":{"name":"modern"}}]},
            {"role":"function","name":"lookup","content":"second"}],
            "response_format":{"type":"json_schema","json_schema":{"name":"format","schema":{"type":"object"}}},
            "tool_choice":{"type":"function","function":{"name":"lookup"}}});
        let fields = original
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let wire = body(&fields, "gpt-4.1", None).ok().unwrap();
        let input = wire["input"].as_array().unwrap();
        assert_eq!(
            input[0]["content"][0]["text"],
            "<thinking>plan</thinking>\ncheck"
        );
        assert_eq!(input[1]["call_id"], "call_legacy_2");
        assert_eq!(input[2]["call_id"], "call_legacy_3");
        assert_eq!(input[3]["call_id"], input[1]["call_id"]);
        assert_eq!(input[4]["call_id"], "call_legacy_1");
        assert_eq!(input[5]["call_id"], input[2]["call_id"]);
        assert_eq!(wire["text"]["format"]["strict"], false);
        assert_eq!(
            wire["tool_choice"],
            json!({"type":"function","name":"lookup"})
        );
    }
}
