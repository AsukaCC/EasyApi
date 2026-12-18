use super::*;
use chat::{arguments, call_id, emit, end, tool_input};
use std::collections::BTreeMap;

// Some compatible providers omit the Responses discriminator or put usage on the event.
pub(in super::super) fn normalize_event(event: &mut Value) {
    if !event["response"].is_object() {
        return;
    }
    let usage = event["response"]["usage"]
        .is_null()
        .then(|| event.get("usage").cloned())
        .flatten();
    if let Some(fields) = event["response"].as_object_mut() {
        fields.entry("object").or_insert_with(|| "response".into());
        if let Some(value) = usage {
            fields.insert("usage".into(), value);
        }
    }
}

fn public_usage(value: &Value) -> Value {
    let count = |v: &Value| v.as_u64().unwrap_or_default();
    let read = count(&value["input_tokens_details"]["cached_tokens"]);
    let create = count(&value["cache_creation_input_tokens"]);
    json!({"input_tokens":count(&value["input_tokens"]).saturating_sub(read).saturating_sub(create),"output_tokens":count(&value["output_tokens"]),
        "cache_read_input_tokens":read,"cache_creation_input_tokens":create})
}
fn stop(response: &Value, tools: bool) -> &'static str {
    match response["status"].as_str() {
        Some("incomplete") if response["incomplete_details"]["reason"] == "max_output_tokens" => {
            "max_tokens"
        }
        Some("completed") if tools => "tool_use",
        _ => "end_turn",
    }
}
fn reasoning(item: &Value) -> String {
    for (field, kind) in [("summary", "summary_text"), ("content", "reasoning_text")] {
        let text: String = chat_request::blocks(&item[field])
            .iter()
            .filter(|p| p["type"] == kind)
            .filter_map(|p| p["text"].as_str())
            .collect();
        if !text.is_empty() {
            return text;
        }
    }
    String::new()
}
fn tool(item: &Value) -> Value {
    json!({"type":"tool_use","name":item["name"],"id":call_id(item["call_id"].as_str().unwrap_or_default()),"input":{}})
}
fn search(item: &Value) -> [Value; 2] {
    let id = format!("srvtoolu_{}", item["id"].as_str().unwrap_or_default());
    [
        json!({"type":"server_tool_use","id":id,"name":"web_search","input":{"query":item["action"]["query"].as_str().unwrap_or_default()}}),
        json!({"type":"web_search_tool_result","tool_use_id":id,"content":[]}),
    ]
}
pub(in super::super) fn completion(response: &Value, model: &str) -> Result<Value> {
    let mut content = Vec::new();
    let mut called = false;
    for item in chat_request::blocks(&response["output"]) {
        match item["type"].as_str() {
            Some("reasoning") => {
                let text = reasoning(item);
                let signature = item["encrypted_content"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty());
                if !text.is_empty() || signature.is_some() {
                    let mut block = json!({"type":"thinking","thinking":text});
                    if let Some(sig) = signature {
                        block["signature"] = sig.into();
                    }
                    content.push(block);
                }
            }
            Some("message") => content.extend(
                chat_request::blocks(&item["content"])
                    .iter()
                    .filter(|p| p["type"] == "output_text")
                    .filter_map(|p| p["text"].as_str().filter(|s| !s.is_empty()))
                    .map(|s| json!({"type":"text","text":s})),
            ),
            Some("function_call") => {
                let mut block = tool(item);
                block["input"] = tool_input(
                    item["name"].as_str().unwrap_or_default(),
                    &item["arguments"],
                )?;
                content.push(block);
                called = true;
            }
            Some("web_search_call") => content.extend(search(item)),
            _ => (),
        }
    }
    if content.is_empty() {
        content.push(json!({"type":"text","text":""}));
    }
    Ok(
        json!({"type":"message","role":"assistant","id":response["id"],"model":model,"content":content,"stop_reason":stop(response,called),"usage":public_usage(&response["usage"])}),
    )
}

#[derive(PartialEq)]
enum Kind {
    Text,
    Thinking,
    Function { read: bool },
}
struct Block {
    index: usize,
    kind: Kind,
    sent: bool,
    pending: String,
    signature: Option<String>,
}
pub(in super::super) struct Stream {
    xai: bool,
    started: bool,
    next: usize,
    called: bool,
    active: BTreeMap<u64, Block>,
    budget: usize,
}
impl Stream {
    pub(in super::super) fn new(limit: usize, xai: bool) -> Self {
        Self {
            xai,
            started: false,
            next: 0,
            called: false,
            active: BTreeMap::new(),
            budget: limit,
        }
    }
    fn start_block(&mut self, out: &mut Vec<u8>, key: u64, kind: Kind, value: Value) -> Result<()> {
        if self.active.contains_key(&key) {
            return Err(upstream());
        }
        self.budget = self
            .budget
            .checked_sub(std::mem::size_of::<Block>())
            .ok_or_else(upstream)?;
        emit(
            out,
            json!({"type":"content_block_start","index":self.next,"content_block":value}),
        );
        self.active.insert(
            key,
            Block {
                index: self.next,
                kind,
                sent: false,
                pending: String::new(),
                signature: None,
            },
        );
        self.next += 1;
        Ok(())
    }
    fn close(&mut self, out: &mut Vec<u8>, key: u64, args: &Value) -> Result<()> {
        let Some(b) = self.active.remove(&key) else {
            return Ok(());
        };
        self.budget += std::mem::size_of::<Block>()
            + b.pending.len()
            + b.signature.as_deref().map_or(0, str::len);
        if let Some(sig) = b.signature {
            emit(
                out,
                json!({"type":"content_block_delta","index":b.index,"delta":{"type":"signature_delta","signature":sig}}),
            );
        }
        if let Kind::Function { read } = b.kind
            && !b.sent
        {
            let raw = args
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&b.pending);
            if !raw.is_empty() {
                if read {
                    arguments(out, b.index, &tool_input("Read", &json!(raw))?.to_string());
                } else {
                    arguments(out, b.index, raw);
                }
            }
        }
        end(out, b.index);
        Ok(())
    }
    fn signature(&mut self, key: u64, item: &Value) -> Result<()> {
        if let Some(sig) = item["encrypted_content"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some(b) = self.active.get_mut(&key)
        {
            self.budget = (self.budget + b.signature.as_deref().map_or(0, str::len))
                .checked_sub(sig.len())
                .ok_or_else(upstream)?;
            b.signature = Some(sig.into());
        }
        Ok(())
    }
    pub(in super::super) fn encode(
        &mut self,
        e: &Value,
        model: &str,
        active_id: Option<&str>,
        terminal: bool,
    ) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        if !self.started {
            let Some(id) = active_id else {
                if !terminal
                    && !matches!(
                        e["type"].as_str(),
                        Some(
                            "response.created"
                                | "response.output_item.added"
                                | "response.output_text.delta"
                        )
                    )
                {
                    return Ok(out);
                }
                return Err(upstream());
            };
            emit(
                &mut out,
                json!({"type":"message_start","message":{"type":"message","role":"assistant","id":id,"model":model,"content":[],"stop_reason":null,"usage":public_usage(&Value::Null)}}),
            );
            self.started = true;
        }
        let key = e["output_index"].as_u64().unwrap_or_default();
        let item = &e["item"];
        let delta = e["delta"].as_str().unwrap_or_default();
        match e["type"].as_str() {
            Some("response.output_item.added") => match item["type"].as_str() {
                Some("reasoning") => {
                    self.start_block(
                        &mut out,
                        key,
                        Kind::Thinking,
                        json!({"type":"thinking","thinking":""}),
                    )?;
                    self.signature(key, item)?;
                }
                Some("custom_tool_call") if self.xai && grok::server_search_item(item) => (),
                Some("function_call" | "custom_tool_call") => {
                    self.start_block(
                        &mut out,
                        key,
                        Kind::Function {
                            read: item["name"] == "Read",
                        },
                        tool(item),
                    )?;
                    self.called = true;
                }
                _ => (),
            },
            Some("response.output_text.delta") if !delta.is_empty() => {
                if !self.active.contains_key(&key) {
                    self.start_block(&mut out, key, Kind::Text, json!({"type":"text","text":""}))?;
                }
                let b = self.active.get(&key).ok_or_else(upstream)?;
                if b.kind != Kind::Text {
                    return Err(upstream());
                }
                emit(
                    &mut out,
                    json!({"type":"content_block_delta","index":b.index,"delta":{"type":"text_delta","text":delta}}),
                );
            }
            Some("response.reasoning_text.delta" | "response.reasoning_summary_text.delta")
                if !delta.is_empty() =>
            {
                if let Some(b) = self.active.get(&key).filter(|b| b.kind == Kind::Thinking) {
                    emit(
                        &mut out,
                        json!({"type":"content_block_delta","index":b.index,"delta":{"type":"thinking_delta","thinking":delta}}),
                    );
                }
            }
            Some(
                "response.function_call_arguments.delta" | "response.custom_tool_call_input.delta",
            ) if !delta.is_empty() => {
                if let Some(b) = self.active.get_mut(&key)
                    && let Kind::Function { read } = b.kind
                {
                    if read {
                        if !b.sent {
                            self.budget =
                                self.budget.checked_sub(delta.len()).ok_or_else(upstream)?;
                            b.pending.push_str(delta);
                            if delta.trim_end().ends_with('}')
                                && serde_json::from_str::<serde::de::IgnoredAny>(&b.pending).is_ok()
                            {
                                arguments(
                                    &mut out,
                                    b.index,
                                    &tool_input("Read", &json!(&b.pending))?.to_string(),
                                );
                                self.budget += b.pending.len();
                                b.pending = String::new();
                                b.sent = true;
                            }
                        }
                    } else {
                        arguments(&mut out, b.index, delta);
                        b.sent = true;
                    }
                }
            }
            Some("response.output_text.done" | "response.function_call_arguments.done") => {
                self.close(&mut out, key, &e["arguments"])?
            }
            Some("response.output_item.done") => {
                if item["type"] == "reasoning" {
                    self.signature(key, item)?;
                }
                self.close(&mut out, key, &item["arguments"])?;
                if item["type"] == "web_search_call" && item["status"] == "completed" {
                    for b in search(item) {
                        emit(
                            &mut out,
                            json!({"type":"content_block_start","index":self.next,"content_block":b}),
                        );
                        end(&mut out, self.next);
                        self.next += 1;
                    }
                }
            }
            _ => (),
        }
        if terminal {
            while let Some((&key, _)) = self.active.first_key_value() {
                self.close(&mut out, key, &Value::Null)?;
            }
            let r = &e["response"];
            let usage = r
                .get("usage")
                .filter(|u| !u.is_null())
                .unwrap_or(&e["usage"]);
            emit(
                &mut out,
                json!({"type":"message_delta","delta":{"stop_reason":stop(r,self.called)},"usage":public_usage(usage)}),
            );
            emit(&mut out, json!({"type":"message_stop"}));
        }
        Ok(out)
    }
}
