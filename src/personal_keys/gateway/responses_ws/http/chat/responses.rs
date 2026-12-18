//! Present the first upstream Chat choice to a synchronous Responses client.
pub(super) mod messages_stream;
pub(super) mod stream;
use super::*;

use std::io::Write;

#[derive(Default)]
struct Events {
    sequence: u64,
    bytes: Vec<u8>,
}
impl Events {
    fn push(&mut self, kind: &str, mut value: Value) {
        value["type"] = kind.into();
        value["sequence_number"] = self.sequence.into();
        self.sequence += 1;
        writeln!(self.bytes, "event: {kind}").expect("memory writer");
        self.bytes.extend_from_slice(b"data: ");
        serde_json::to_writer(&mut self.bytes, &value).expect("JSON value");
        self.bytes.extend_from_slice(b"\n\n");
    }
}

pub(super) fn generated_id(prefix: &str) -> String {
    format!(
        "{prefix}_{}",
        hex::encode(&uuid::Uuid::new_v4().as_bytes()[..12])
    )
}

pub(super) fn message_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["type"] == "text")
        .filter_map(|p| p["text"].as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

use response_input::{custom_input, search_arguments};

#[derive(Clone, Copy, PartialEq)]
enum ToolKind {
    Function,
    Custom,
    Search,
}
impl ToolKind {
    fn declared(tools: &response_input::ToolNames, name: &str) -> Self {
        if tools.custom.contains(name) {
            Self::Custom
        } else if tools.search && name == "tool_search" {
            Self::Search
        } else {
            Self::Function
        }
    }
    fn item(
        self,
        tools: &response_input::ToolNames,
        id: &str,
        call_id: &str,
        name: &str,
        args: &str,
        status: &str,
    ) -> Value {
        let mut item = json!({"id":id,"call_id":call_id,"status":status});
        match self {
            Self::Function => {
                item["type"] = "function_call".into();
                item["name"] = name.into();
                item["arguments"] = args.into();
                tools.restore(&mut item);
            }
            Self::Custom => {
                item["type"] = "custom_tool_call".into();
                item["name"] = name.into();
                item["input"] = custom_input(args).into();
            }
            Self::Search => {
                item["type"] = "tool_search_call".into();
                item["execution"] = "client".into();
                item["arguments"] = search_arguments(args);
            }
        }
        item
    }
}

/// Complete a buffered Messages response using the original client's model and tool names.
pub(super) fn from_messages(
    mut response: Value,
    model: &str,
    tokens: TextTokens,
    tools: &response_input::ToolNames,
) -> Value {
    let mut output = Vec::new();
    let mut text = Vec::new();
    for mut item in std::mem::take(response["output"].as_array_mut().expect("assembled output")) {
        match item["type"].as_str() {
            Some("message") => {
                if item["content"][0]["text"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                {
                    text.push(item["content"][0].take());
                }
            }
            Some("reasoning")
                if item["summary"][0]["text"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()) =>
            {
                item["id"] = generated_id("item").into();
                output.push(item);
            }
            Some("function_call") => {
                let name = item["name"].as_str().unwrap_or_default();
                output.push(ToolKind::declared(tools, name).item(
                    tools,
                    &generated_id("item"),
                    item["call_id"].as_str().unwrap_or_default(),
                    name,
                    item["arguments"].as_str().unwrap_or("{}"),
                    "completed",
                ));
            }
            _ => (),
        }
    }
    if text.is_empty() && output.is_empty() {
        text.push(json!({"type":"output_text","text":""}));
    }
    if !text.is_empty() {
        output.push(json!({"id":generated_id("item"),"type":"message","role":"assistant","status":"completed","content":text}));
    }
    if response["id"].as_str().is_none_or(str::is_empty) {
        response["id"] = generated_id("resp").into();
    }
    response["model"] = model.into();
    response["object"] = "response".into();
    response["created_at"] = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .timestamp()
        .into();
    response["output"] = output.into();
    response["usage"] = messages_usage(tokens);
    response
}

fn messages_usage(tokens: TextTokens) -> Value {
    let input = tokens.full_input();
    let mut usage = json!({"input_tokens":input,"output_tokens":tokens.output,"total_tokens":input+tokens.output});
    if tokens.cached > 0 {
        usage["input_tokens_details"] = json!({"cached_tokens":tokens.cached});
    }
    if tokens.writes.total > 0 {
        usage["cache_creation_input_tokens"] = tokens.writes.total.into();
    }
    usage
}

pub(super) fn completion(
    reply: &Value,
    model: &str,
    tokens: TextTokens,
    tools: &response_input::ToolNames,
) -> Value {
    let choice = &reply["choices"][0];
    let message = &choice["message"];
    let reasoning = ["reasoning_content", "reasoning"]
        .iter()
        .find_map(|k| message[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let calls = message["tool_calls"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut output = Vec::new();
    if !reasoning.is_empty() {
        output.push(json!({"id":generated_id("item"),"type":"reasoning","summary":[{"type":"summary_text","text":reasoning}]}));
    }
    let mut text = message_text(&message["content"]);
    if text.is_empty() && calls.is_empty() && !reasoning.trim().is_empty() {
        text = reasoning.to_owned();
    }
    if !text.is_empty() || calls.is_empty() {
        output.push(json!({"id":generated_id("item"),"type":"message","status":"completed","role":"assistant","content":[{"type":"output_text","text":text}]}));
    }
    for tool in calls {
        let f = &tool["function"];
        let name = f["name"].as_str().unwrap_or_default();
        let arguments = f["arguments"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("{}");
        let item = ToolKind::declared(tools, name).item(
            tools,
            &generated_id("item"),
            tool["id"].as_str().unwrap_or_default(),
            name,
            arguments,
            "completed",
        );
        output.push(item);
    }
    let id = reply["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| generated_id("resp"));
    let created = reply["created"]
        .as_i64()
        .filter(|n| *n > 0)
        .unwrap_or_else(|| {
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
        });
    let usage = public_usage(&reply["usage"], tokens);
    let mut result = json!({"id":id,"object":"response","created_at":created,"model":model,"status":"completed","output":output,"usage":usage});
    if choice["finish_reason"] == "length" {
        result["status"] = "incomplete".into();
        result["incomplete_details"] = json!({"reason":"max_output_tokens"});
    }
    result
}

fn public_usage(src: &Value, tokens: TextTokens) -> Value {
    let mut usage = text_usage::public_usage(src, tokens);
    if usage["total_tokens"].is_null() {
        usage["total_tokens"] =
            (usage["input_tokens"].as_u64().unwrap_or_default() + tokens.output).into();
    }
    usage
}
