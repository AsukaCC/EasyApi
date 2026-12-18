//! Convert Responses text, history and client tools to a Chat request.
mod discoveries;
mod native;
mod passthrough;
pub(super) use passthrough::needs_adaptation;
mod tools;
use super::{Result, invalid};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
pub(in crate::personal_keys::gateway::responses_ws) use tools::ToolNames;
pub(in crate::personal_keys::gateway::responses_ws) use tools::client_tool;
pub(super) use tools::hosted_search;

fn text_parts(v: &Value, separator: &str) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["text"].as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

fn chat_image(url: &str) -> Value {
    json!({"type":"image_url","image_url":{"url":url}})
}

fn message_content(role: &str, content: &Value) -> Value {
    let is_image =
        |part: &Value| matches!(part["type"].as_str(), Some("input_image" | "image_url"));
    if role == "user"
        && let Some(parts) = content.as_array()
        && parts
            .iter()
            .any(|part| is_image(part) && super::paid::image_url(part).is_some())
    {
        return parts
            .iter()
            .filter_map(|part| {
                if is_image(part) {
                    super::paid::image_url(part).map(chat_image)
                } else {
                    part["text"]
                        .as_str()
                        .filter(|text| !text.is_empty())
                        .map(|text| json!({"type":"text","text":text}))
                }
            })
            .collect::<Vec<_>>()
            .into();
    }
    text_parts(content, "\n\n").into()
}

fn join_assistant(left: Value, right: Value) -> Value {
    let blank = |v: &Value| {
        v.is_null()
            || v.as_str().is_some_and(|s| s.trim().is_empty())
            || v.as_array().is_some_and(Vec::is_empty)
    };
    if blank(&left) {
        return right;
    }
    if blank(&right) {
        return left;
    }
    if let (Some(a), Some(b)) = (left.as_str(), right.as_str()) {
        return format!("{a}\n\n{b}").into();
    }
    let mut out = Vec::new();
    for content in [left, right] {
        match content {
            Value::Array(parts) => out.extend(parts),
            text => out.push(json!({"type":"text","text":text})),
        }
    }
    Value::Array(out)
}

fn messages(src: &Map<String, Value>) -> Result<Vec<Value>> {
    let mut built = Vec::new();
    if let Some(s) = src
        .get("instructions")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        built.push(json!({"role":"system","content":s}));
    }
    let input = src
        .get("input")
        .ok_or_else(|| invalid("Missing Responses input"))?;
    if input.is_string() {
        built.push(json!({"role":"user","content":input}));
        return Ok(built);
    }
    let mut reasoning = String::new();
    for item in input
        .as_array()
        .ok_or_else(|| invalid("Invalid Responses input"))?
    {
        match item["type"].as_str().unwrap_or("message") {
            "reasoning" => {
                let summary = text_parts(&item["summary"], "\n");
                let text = if summary.is_empty() {
                    text_parts(&item["content"], "\n")
                } else {
                    summary
                };
                if !text.is_empty() {
                    reasoning = text;
                }
            }
            "function_call" | "custom_tool_call" | "tool_search_call" => {
                let name = match (
                    item["type"].as_str(),
                    item["namespace"].as_str().filter(|s| !s.is_empty()),
                    item["name"].as_str(),
                ) {
                    (Some("function_call"), Some(ns), Some(name)) => {
                        tools::flatten(ns, name).into()
                    }
                    (Some("tool_search_call"), _, _) => "tool_search".into(),
                    _ => item["name"].clone(),
                };
                let args = if item["type"] == "custom_tool_call" {
                    json!({"input":item["input"].as_str().unwrap_or_default()}).to_string()
                } else if item["type"] == "tool_search_call" {
                    match &item["arguments"] {
                        Value::Null => "{}".to_owned(),
                        Value::String(s) if s == "null" => "{}".to_owned(),
                        Value::String(s) if !s.is_empty() => s.clone(),
                        raw => raw.to_string(),
                    }
                } else {
                    match &item["arguments"] {
                        Value::Null => "{}".into(),
                        Value::String(s) if s.trim().is_empty() => "{}".into(),
                        Value::String(s) => s.clone(),
                        args => args.to_string(),
                    }
                };
                if built.last().is_none_or(|m| m["role"] != "assistant") {
                    built.push(json!({"role":"assistant"}));
                }
                let m = built.last_mut().expect("assistant message");
                if m["reasoning_content"].is_null() && !reasoning.is_empty() {
                    m["reasoning_content"] = std::mem::take(&mut reasoning).into();
                }
                if m["tool_calls"].is_null() {
                    m["tool_calls"] = json!([]);
                }
                m["tool_calls"].as_array_mut().expect("tool calls").push(json!({"type":"function","id":item["call_id"],"function":{"name":name,"arguments":args}}));
                reasoning.clear();
            }
            "function_call_output" | "custom_tool_call_output" | "tool_search_output" => {
                let id = item["call_id"].as_str().unwrap_or_default();
                let content = if item["type"] == "tool_search_output" {
                    let value = item
                        .get("output")
                        .filter(|v| !v.is_null())
                        .unwrap_or(&item["tools"]);
                    match value {
                        Value::Null => String::new(),
                        Value::String(s) => s.clone(),
                        v => v.to_string(),
                    }
                    .into()
                } else {
                    item["output"].clone()
                };
                built.push(json!({"role":"tool","tool_call_id":id,"content":content}));
                reasoning.clear();
            }
            "input_text" | "text" => {
                built.push(json!({"role":"user","content":item["text"]}));
                reasoning.clear();
            }
            "input_image" => {
                built.push(json!({"role":"user","content":[chat_image(super::paid::image_url(item).unwrap_or_default())]}));
                reasoning.clear();
            }
            "message" => {
                let role = match item["role"].as_str() {
                    Some("developer") => "system",
                    Some(s) => s,
                    None => "user",
                };
                let content = message_content(role, &item["content"]);
                if role == "assistant"
                    && let Some(prev) = built.last_mut().filter(|prev| {
                        prev["role"] == "assistant"
                            && prev["tool_calls"].as_array().is_some_and(|v| !v.is_empty())
                    })
                {
                    let previous = prev["content"].take();
                    prev["content"] = join_assistant(previous, content);
                } else {
                    built.push(json!({"role":role,"content":content}));
                }
                if role != "assistant" {
                    reasoning.clear();
                }
            }
            _ => reasoning.clear(),
        }
    }

    let mut out = pair_tool_replies(built);
    let leading = out.iter().take_while(|m| m["role"] == "system").count();
    for m in &mut out[leading..] {
        if m["role"] == "system" {
            m["role"] = "user".into();
        }
    }
    if leading > 1 {
        let merged = out[..leading]
            .iter()
            .filter_map(|m| m["content"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        out.splice(
            ..leading,
            (!merged.is_empty()).then(|| json!({"role":"system","content":merged})),
        );
    }
    Ok(out)
}

pub(super) fn pair_tool_replies(mut built: Vec<Value>) -> Vec<Value> {
    // A reply ends the preceding assistant turn, even when the next item is
    // another tool call. Move named replies only after constructing the turns.
    let mut replies = HashMap::new();
    built.retain_mut(|message| {
        if message["role"] == "tool"
            && let Some(id) = message["tool_call_id"].as_str().filter(|id| !id.is_empty())
        {
            replies.insert(id.to_owned(), message.take());
            return false;
        }
        true
    });
    let mut out = Vec::new();
    for mut m in built {
        if let Some(calls) = m.get_mut("tool_calls").and_then(Value::as_array_mut) {
            calls.retain(|call| {
                call["id"]
                    .as_str()
                    .is_some_and(|id| replies.contains_key(id))
            });
            let answers: Vec<_> = calls
                .iter()
                .filter_map(|call| replies.get(call["id"].as_str()?))
                .cloned()
                .collect();
            if calls.is_empty() {
                if m["content"].as_str().is_none_or(str::is_empty) {
                    continue;
                }
                m.as_object_mut().expect("message").remove("tool_calls");
            }
            out.push(m);
            out.extend(answers);
        } else {
            out.push(m);
        }
    }
    out
}

pub(super) fn to_chat(
    src: &Map<String, Value>,
    names: &mut ToolNames,
) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    out.insert("messages".into(), messages(src)?.into());
    for (from, to) in [
        ("model", "model"),
        ("max_output_tokens", "max_completion_tokens"),
        ("temperature", "temperature"),
        ("top_p", "top_p"),
        ("stream", "stream"),
        ("service_tier", "service_tier"),
        ("parallel_tool_calls", "parallel_tool_calls"),
    ] {
        if let Some(v) = src.get(from).filter(|v| !v.is_null()) {
            out.insert(to.into(), v.clone());
        }
    }
    if let Some(e) = src
        .get("reasoning")
        .and_then(|r| r.get("effort"))
        .filter(|e| !e.is_null())
    {
        out.insert("reasoning_effort".into(), e.clone());
    }
    if let Some(format) = src
        .get("text")
        .and_then(|v| v.get("format"))
        .filter(|v| !v.is_null())
    {
        let mut format = format.clone();
        if format["type"] == "json_schema"
            && format.get("json_schema").is_none()
            && let Some(fields) = format.as_object_mut().filter(|o| o.len() > 1)
        {
            fields.remove("type");
            format = json!({"type":"json_schema","json_schema":fields});
        }
        out.insert("response_format".into(), format);
    }
    let tools = names.lower(src)?;
    if !tools.is_empty() {
        if let Some(choice) = src.get("tool_choice") {
            if choice.is_string() {
                out.insert("tool_choice".into(), choice.clone());
            } else if choice["type"] == "tool_search" && names.search {
                out.insert(
                    "tool_choice".into(),
                    json!({"type":"function","function":{"name":"tool_search"}}),
                );
            } else if matches!(choice["type"].as_str(), Some("function" | "custom")) {
                let name = choice["name"]
                    .as_str()
                    .or_else(|| choice["function"]["name"].as_str());
                if let Some(name) =
                    name.filter(|n| tools.iter().any(|t| t["function"]["name"] == *n))
                {
                    out.insert(
                        "tool_choice".into(),
                        json!({"type":"function","function":{"name":name}}),
                    );
                }
            }
        }
        out.insert("tools".into(), tools.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_history_retains_arguments_and_prefers_explicit_output() {
        for (args, wire) in [
            (json!(null), "{}"),
            (json!("null"), "{}"),
            (json!(""), "\"\""),
            (json!("  "), "  "),
            (json!([1]), "[1]"),
        ] {
            let src = json!({"input":[{"type":"tool_search_call","call_id":"s","arguments":args},
                {"type":"tool_search_output","call_id":"s","output":"", "tools":[{"type":"custom","name":"one"}]}]});
            let rows = messages(src.as_object().unwrap()).ok().unwrap();
            assert_eq!(rows[0]["tool_calls"][0]["function"]["arguments"], wire);
            assert_eq!(rows[1]["content"], "");
        }
    }

    #[test]
    fn a_reply_separates_two_sequential_assistant_calls() {
        let src = json!({"input":[
            {"type":"function_call","name":"step","call_id":"a"},
            {"type":"function_call_output","call_id":"a","output":"1"},
            {"type":"function_call","name":"step","call_id":"b"},
            {"type":"function_call_output","call_id":"b","output":"2"}
        ]});
        let rows = messages(src.as_object().unwrap())
            .ok()
            .expect("valid calls");
        assert_eq!(rows.len(), 4);
        for (turn, id) in rows.chunks_exact(2).zip(["a", "b"]) {
            assert_eq!(turn[0]["tool_calls"].as_array().unwrap().len(), 1);
            assert_eq!(turn[0]["tool_calls"][0]["id"], id);
            assert_eq!(turn[1]["tool_call_id"], id);
        }
    }

    #[test]
    fn text_prompt_and_tool_replies_follow_the_assistant_call_order() {
        let src = json!({"instructions":"first","input":[
            {"role":"developer","content":"second"},
            {"role":"user","content":"start"},
            {"type":"custom_tool_call_output","call_id":"b","output":"stale"},
            {"type":"function_call_output","call_id":"unused","output":"orphan"},
            {"type":"reasoning","summary":[{"text":"why"}]},
            {"type":"function_call","name":"lookup","call_id":"a","arguments":"{}"},
            {"type":"custom_tool_call","name":"write","call_id":"b","input":"note"},
            {"type":"function_call","name":"unfinished","call_id":"c"},
            {"role":"developer","content":"follow up"},
            {"type":"custom_tool_call_output","call_id":"b","output":"new"},
            {"type":"function_call_output","call_id":"a","output":"found"}
        ],"tools":[{"type":"custom","name":"write"}],"tool_choice":{"type":"custom","name":"write"}});
        let out = to_chat(src.as_object().unwrap(), &mut ToolNames::default())
            .ok()
            .expect("valid tool history");
        let rows = out["messages"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows[0],
            json!({"role":"system","content":"first\n\nsecond"})
        );
        assert_eq!(rows[2]["reasoning_content"], "why");
        let calls = rows[2]["tool_calls"].as_array().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["id"], "a");
        assert_eq!(calls[1]["id"], "b");
        assert_eq!(
            serde_json::from_str::<Value>(calls[1]["function"]["arguments"].as_str().unwrap())
                .unwrap(),
            json!({"input":"note"})
        );
        assert_eq!(
            rows[3],
            json!({"role":"tool","tool_call_id":"a","content":"found"})
        );
        assert_eq!(
            rows[4],
            json!({"role":"tool","tool_call_id":"b","content":"new"})
        );
        assert_eq!(rows[5], json!({"role":"user","content":"follow up"}));
        assert_eq!(
            out["tool_choice"],
            json!({"type":"function","function":{"name":"write"}})
        );
        assert_eq!(
            out["tools"][0]["function"]["parameters"]["required"],
            json!(["input"])
        );
    }
}

#[cfg(test)]
mod namespace_tests {
    use super::*;

    #[test]
    fn history_and_declarations_share_the_same_bounded_utf8_name() {
        let ns = "目录".repeat(12);
        let src = json!({"tools":[{"type":"namespace","name":ns,"children":[{"type":"function","name":"read"}]}],
            "input":[{"type":"additional_tools","tools":[{"type":"namespace","name":ns,"tools":[{"type":"function","name":"read"}]}]},
                {"type":"function_call","namespace":ns,"name":"read","arguments":"{}","call_id":"test"},
                {"type":"function_call_output","call_id":"test","output":"ok"}]});
        let mut names = ToolNames::default();
        let wire = to_chat(src.as_object().unwrap(), &mut names).ok().unwrap();
        let tools = wire["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 1);
        let flat = tools[0]["function"]["name"].as_str().unwrap();
        assert_eq!(flat, format!("{}__53162600", "目录".repeat(9)));
        assert_eq!(
            wire["messages"][0]["tool_calls"][0]["function"]["name"],
            flat
        );
        assert_eq!(names.namespaces[flat], (ns, "read".to_owned()));
    }

    #[test]
    fn oauth_namespace_rewrite_preserves_native_tools_and_restores_calls() {
        let native = json!({"type":"namespace","name":"image_gen","tools":[{"type":"function","name":"draw"}]});
        let custom = json!({"type":"custom","name":"format"});
        let child =
            json!({"type":"function","name":"read","strict":true,"parameters":{"type":"object"}});
        let mut request = json!({
            "tools":[native,custom,{"type":"namespace","name":"files","children":[child,child]}],
            "input":[{"type":"function_call","name":"read","namespace":"files","call_id":"old"}],
            "tool_choice":{"type":"namespace","name":"files"}
        });
        let mut names = ToolNames::default();
        names
            .lower_oauth_namespaces(request.as_object_mut().unwrap())
            .ok()
            .unwrap();
        let mut flat = child;
        flat["name"] = "files__read".into();
        assert_eq!(request["tools"], json!([native, custom, flat]));
        assert_eq!(request["tool_choice"], "auto");
        assert_eq!(
            request["input"][0],
            json!({"type":"function_call","name":"files__read","call_id":"old"})
        );
        let mut event = json!({"type":"response.output_item.done","item":{"type":"function_call","name":"files__read","call_id":"new"}});
        assert!(names.restore_payload(&mut event));
        assert_eq!(
            event["item"],
            json!({"type":"function_call","name":"read","namespace":"files","call_id":"new"})
        );
    }

    #[test]
    fn lowering_rejects_flat_name_collisions_in_either_order() {
        let namespace =
            json!({"type":"namespace","name":"files","tools":[{"type":"function","name":"read"}]});
        let top = json!({"type":"custom","name":"files__read"});
        for tools in [json!([top, namespace]), json!([namespace, top])] {
            let src = json!({"tools":tools,"input":"read"});
            let result = to_chat(src.as_object().unwrap(), &mut ToolNames::default());
            assert!(matches!(result,Err(e) if e.0 == 400));
            let mut fields = src.as_object().unwrap().clone();
            assert!(
                matches!(ToolNames::default().lower_oauth_namespaces(&mut fields), Err(e) if e.0 == 400)
            );
        }
    }
}

pub(super) fn custom_input(arguments: &str) -> String {
    let trimmed = arguments.trim();
    if trimmed == "null" {
        return String::new();
    }
    let Ok(Value::Object(fields)) = serde_json::from_str(trimmed) else {
        return trimmed.to_owned();
    };
    if fields.is_empty() || fields.get("input") == Some(&Value::Null) {
        return String::new();
    }
    fields
        .get("input")
        .and_then(Value::as_str)
        .unwrap_or(trimmed)
        .to_owned()
}

pub(super) fn search_arguments(args: &str) -> Value {
    if args.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(args).unwrap_or_else(|_| Value::String(args.to_owned()))
    }
}

#[test]
fn bridge_merges_assistant_text_after_call_and_keeps_object_arguments() {
    let src = json!({"input":[{"role":"assistant","content":"before"},{"type":"function_call","call_id":"a","name":"lookup","arguments":{"page":2}},{"role":"assistant","content":"after"},{"type":"function_call_output","call_id":"a","output":"done"}]});
    let rows = messages(src.as_object().unwrap()).ok().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["content"], "before\n\nafter");
    assert_eq!(
        rows[0]["tool_calls"][0]["function"]["arguments"],
        r#"{"page":2}"#
    );
    assert_eq!(rows[1]["role"], "tool");
}
