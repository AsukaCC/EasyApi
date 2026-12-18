//! Convert client declarations and replay to the xAI Responses function format.
use super::super::{Result, response_input::ToolNames};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

mod media;
pub(super) mod replay;

pub(in super::super) fn has_images(input: &Value) -> bool {
    input.as_array().map_or_else(
        || media::attached(input),
        |items| items.iter().any(media::attached),
    )
}

pub(in super::super) fn extra_replay_item(item: &Value) -> bool {
    replay::message(item)
        || matches!(text(item, "role"), "tool" | "function")
        || text(item, "type") == "tool_search_call_output"
        || text(item, "type") == "function_call_output" && !item["output"].is_string()
}

pub(in super::super) fn single_replay_item(item: &Value) -> bool {
    extra_replay_item(item)
        || matches!(
            text(item, "type"),
            "function_call"
                | "function_call_output"
                | "custom_tool_call"
                | "custom_tool_call_output"
                | "tool_search_call"
                | "tool_search_output"
        )
}

pub(in super::super) fn adapt(wire: &mut Value, names: &mut ToolNames) -> Result<()> {
    let body = wire.as_object_mut().expect("Responses request");
    promote(body);
    if let Some(input) = body.get_mut("input") {
        if input.is_object() {
            *input = Value::Array(vec![input.take()]);
        }
        if let Some(items) = input.as_array_mut() {
            items.iter_mut().for_each(media::prepare);
        }
    }
    names.lower_declarations(body).map_err(|mut error| {
        if error.0 == 400 {
            error.1 = "invalid_tool_declaration";
        }
        error
    })?;
    if let Some(items) = body.get_mut("input").and_then(Value::as_array_mut) {
        replay::normalize(items);
    }
    let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) else {
        body.remove("tool_choice");
        return Ok(());
    };
    tools.retain(|t| {
        matches!(
            t["type"].as_str(),
            Some("function" | "web_search" | "x_search")
        )
    });
    for tool in tools.iter_mut().filter(|t| t["type"] == "function") {
        if tool["parameters"].is_null() {
            tool["parameters"] = json!({"type":"object","properties":{}});
        } else if ["anyOf", "oneOf"].iter().any(|k| {
            tool["parameters"][k].as_array().is_some_and(|branches| {
                branches.iter().any(|b| {
                    !b["type"]
                        .as_str()
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case("object"))
                })
            })
        }) {
            tool["parameters"] =
                json!({"type":"object","properties":{},"additionalProperties":true});
            if tool["strict"] == true {
                tool["strict"] = false.into();
            }
        }
    }
    if tools.is_empty() {
        body.remove("tools");
        body.remove("tool_choice");
    } else if let Some(choice) = body.get("tool_choice") {
        let kind = text(choice, "type");
        let unsupported = !matches!(kind, "" | "function" | "web_search" | "x_search");
        let wanted = name(choice);
        if unsupported
            || kind == "function"
                && !wanted.is_empty()
                && !body["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| text(tool, "type") == "function" && name(tool) == wanted)
        {
            body.remove("tool_choice");
        }
    }
    Ok(())
}

fn name(item: &Value) -> &str {
    let name = text(item, "name");
    if name.is_empty() {
        text(&item["function"], "name")
    } else {
        name
    }
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default().trim()
}

fn key(tool: &Value) -> String {
    let kind = text(tool, "type");
    let name = text(tool, "name");
    if !kind.is_empty() && !name.is_empty() {
        format!("type:{kind}\0name:{name}")
    } else {
        format!("json:{}", super::super::chat_bridge::cache::seed_json(tool))
    }
}

fn promote(body: &mut Map<String, Value>) {
    let Some(input) = body.get_mut("input").and_then(Value::as_array_mut) else {
        return;
    };
    let mut extra = Vec::new();
    input.retain_mut(|item| {
        if text(item, "type") != "additional_tools" {
            return true;
        }
        if let Some(tools) = item.get_mut("tools").and_then(Value::as_array_mut) {
            extra.append(tools);
        }
        false
    });
    if extra.is_empty() {
        return;
    }
    let tools = body.entry("tools").or_insert(Value::Null);
    if !tools.is_array() {
        *tools = Value::Array(Vec::new());
    }
    let tools = tools.as_array_mut().expect("initialized tool declarations");
    let mut seen: HashSet<String> = tools.iter().map(key).collect();
    tools.extend(extra.into_iter().filter(|t| seen.insert(key(t))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_pairs_out_of_order_and_ambiguous_outputs() {
        let mut wire = json!({"input":[
            {"type":"function_call_output","id":"alias","output":{"answer":1}},
            {"type":"function_call","id":"alias","name":"read"},
            {"type":"function_call","id":"same","call_id":"grok_replay_call_1","name":"read"},
            {"type":"function_call","id":"same","call_id":"b","name":"read"},
            {"type":"function_call_output","id":"same","output":"orphan"},
            {"type":"function_call_output","call_id":"b","output":""},
            {"type":"message","role":"assistant","content":[{"type":"output_text","text":"old reply"}],"id":"partial"},
        ]});
        assert!(adapt(&mut wire, &mut ToolNames::default()).is_ok());
        let input = wire["input"].as_array().unwrap();
        assert_eq!(input[0]["call_id"], input[1]["call_id"]);
        assert_eq!(input[0]["output"], r#"{"answer":1}"#);
        assert_ne!(input[4]["call_id"], input[2]["call_id"]);
        assert_ne!(input[4]["call_id"], input[3]["call_id"]);
        assert_ne!(input[1]["call_id"], input[2]["call_id"]);
        assert_eq!(
            input[5],
            json!({"type":"function_call_output","call_id":"b","output":"(empty)"})
        );
        assert_eq!(
            input[6],
            json!({"type":"message","role":"assistant","content":"old reply"})
        );
    }

    #[test]
    fn vision_message_preserves_file_references_and_skips_empty_parts() {
        let parts = json!([{"type":"input_text","text":"describe"},{"type":"input_image","file_id":"fixture-file"},
            {"type":"image_url","image_url":{"url":"fixture:image"}},{"type":"input_image","file_data":"fixture-data"}]);
        let mut wire = json!({"input":{"type":"message","content":parts}});
        let content = wire["input"]["content"].as_array_mut().unwrap();
        content.push(json!({"type":"image_url","image_url":{"url":"data:image/png;base64, "}}));
        content.push(json!({"type":"text","text":" "}));
        assert!(single_replay_item(&wire["input"]));
        assert!(adapt(&mut wire, &mut ToolNames::default()).is_ok());
        assert_eq!(
            wire["input"],
            json!([{"type":"message","role":"user","content":parts}])
        );
    }

    #[test]
    fn consecutive_tool_images_follow_paired_outputs_before_the_next_item() {
        let mut wire = json!({"tools":[{"type":"custom","name":"note"}], "input":[
            {"type":"custom_tool_call","name":"note","call_id":"a","input":"old"},
            {"type":"function_call","id":"alias","call_id":"b","name":"scan"},
            {"type":"custom_tool_call_output","images":[{"file_url":{"url":"fixture:first"}}],"output":[
                {"type":"text","text":" one "},{"type":"image_url","image_url":{"url":"fixture:second"}},
                {"type":"output_text","text":"two"}]},
            {"role":"tool","id":"alias","content":{"results":[{"images":["fixture:third","data:image/png;base64, "]}]}},
            {"role":"user","content":"next"},
            {"type":"function_call_output","call_id":"c","output":[{"type":"image","url":"data:image/png;base64,"}]}
        ]});
        assert!(adapt(&mut wire, &mut ToolNames::default()).is_ok());
        let items = wire["input"].as_array().unwrap();
        assert_eq!(items.len(), 7);
        assert_eq!(
            items[2],
            json!({"type":"function_call_output","call_id":"a","output":"one\ntwo"})
        );
        assert_eq!(
            items[3],
            json!({"type":"function_call_output","call_id":"b","output":"(empty)"})
        );
        assert_eq!(
            items[4],
            json!({"role":"user","type":"message","content":[
            {"type":"input_text","text":"[Tool output media for call a]"},
            {"type":"input_image","image_url":"fixture:first"},{"type":"input_image","image_url":"fixture:second"},
            {"type":"input_text","text":"[Tool output media for call b]"},{"type":"input_image","image_url":"fixture:third"}]})
        );
        assert_eq!(items[5]["content"], "next");
        assert_eq!(
            serde_json::from_str::<Value>(items[6]["output"].as_str().unwrap()).unwrap(),
            json!([{"type":"image","url":"data:image/png;base64,"}])
        );
    }

    #[test]
    fn promoted_tools_and_completed_discoveries_share_the_request_mapping() {
        let mut wire = json!({"tools":[{"type":"custom","name":"note"}],"tool_choice":{"type":"tool_search"},
            "input":[{"type":"additional_tools","tools":[{"type":"custom","name":"note"},{"type":"tool_search"}]},
                {"type":"tool_search_call","call_id":"find","arguments":{"query":"catalog"}},
                {"type":"tool_search_output","call_id":"find","output":{"groups":["catalog"]},
                    "tools":[{"type":"function","name":"lookup","strict":true,"parameters":{"oneOf":[{"type":"string"}]}}]}]});
        let mut names = ToolNames::default();
        assert!(adapt(&mut wire, &mut names).is_ok());
        assert_eq!(wire["tools"].as_array().unwrap().len(), 3);
        assert_eq!(wire["tools"][2]["strict"], false);
        assert_eq!(wire["tools"][2]["parameters"]["additionalProperties"], true);
        assert_eq!(
            wire["tool_choice"],
            json!({"type":"function","name":"tool_search"})
        );
        assert_eq!(wire["input"][1]["output"], r#"{"groups":["catalog"]}"#);
        let mut output = json!({"type":"function_call","name":"tool_search","arguments":"{}"});
        assert!(names.restore_payload(&mut output));
        assert_eq!(output["type"], "tool_search_call");
    }
}
