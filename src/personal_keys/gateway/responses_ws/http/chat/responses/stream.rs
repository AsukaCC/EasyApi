//! Chat SSE chunks become ordered Responses items. The terminal response reuses the published items.
use super::*;
use std::collections::BTreeMap;

struct Part {
    id: String,
    index: usize,
    reasoning: bool,
    text: String,
}
impl Part {
    fn open(index: usize, reasoning: bool, events: &mut Events) -> Self {
        let id = generated_id("item");
        let item = if reasoning {
            json!({"id":id,"type":"reasoning","status":"in_progress"})
        } else {
            json!({"id":id,"type":"message","role":"assistant","content":[],"status":"in_progress"})
        };
        events.push(
            "response.output_item.added",
            json!({"output_index":index,"item":item}),
        );
        let part = Self {
            id,
            index,
            reasoning,
            text: String::new(),
        };
        let mut fields = part.fields();
        fields["part"] = part.content();
        events.push(
            if reasoning {
                "response.reasoning_summary_part.added"
            } else {
                "response.content_part.added"
            },
            fields,
        );
        part
    }
    fn fields(&self) -> Value {
        let mut fields = json!({"output_index":self.index,"item_id":self.id});
        fields[if self.reasoning {
            "summary_index"
        } else {
            "content_index"
        }] = 0.into();
        fields
    }
    fn content(&self) -> Value {
        json!({"type":if self.reasoning {"summary_text"} else {"output_text"},"text":self.text})
    }
    fn append(&mut self, text: &str, events: &mut Events) {
        self.text.push_str(text);
        let mut fields = self.fields();
        fields["delta"] = text.into();
        events.push(
            if self.reasoning {
                "response.reasoning_summary_text.delta"
            } else {
                "response.output_text.delta"
            },
            fields,
        );
    }
    fn close(self, output: &mut [Value], events: &mut Events) {
        let mut fields = self.fields();
        fields["text"] = self.text.as_str().into();
        events.push(
            if self.reasoning {
                "response.reasoning_summary_text.done"
            } else {
                "response.output_text.done"
            },
            fields,
        );
        let mut fields = self.fields();
        fields["part"] = self.content();
        events.push(
            if self.reasoning {
                "response.reasoning_summary_part.done"
            } else {
                "response.content_part.done"
            },
            fields,
        );
        let item = if self.reasoning {
            json!({"id":self.id,"type":"reasoning","summary":[self.content()],"status":"completed"})
        } else {
            json!({"id":self.id,"type":"message","content":[self.content()],"role":"assistant","status":"completed"})
        };
        events.push(
            "response.output_item.done",
            json!({"output_index":self.index,"item":item}),
        );
        output[self.index] = item;
    }
}

struct Tool {
    index: usize,
    id: String,
    call_id: String,
    name: String,
    arguments: String,
    kind: Option<ToolKind>,
}
impl Tool {
    fn delta(&self, arguments: &str, events: &mut Events) {
        if !arguments.is_empty() && self.kind == Some(ToolKind::Function) {
            events.push(
                "response.function_call_arguments.delta",
                json!({"output_index":self.index,"item_id":self.id,
                "call_id":self.call_id,"name":self.name,"delta":arguments}),
            );
        }
    }
    fn announce(&mut self, names: &response_input::ToolNames, force: bool, events: &mut Events) {
        if self.kind.is_some()
            || (!force
                && self.name.is_empty()
                && (names.search || !names.custom.is_empty() || !names.namespaces.is_empty()))
        {
            return;
        }
        let kind = ToolKind::declared(names, &self.name);
        self.kind = Some(kind);
        let item = kind.item(
            names,
            &self.id,
            &self.call_id,
            &self.name,
            "",
            "in_progress",
        );
        events.push(
            "response.output_item.added",
            json!({"output_index":self.index,"item":item}),
        );
        self.delta(&self.arguments, events);
    }
    fn close(
        mut self,
        names: &response_input::ToolNames,
        output: &mut [Value],
        events: &mut Events,
    ) {
        self.announce(names, true, events);
        let arguments = if self.arguments.trim().is_empty() {
            "{}"
        } else {
            &self.arguments
        };
        let kind = self.kind.expect("announced tool");
        let item = kind.item(
            names,
            &self.id,
            &self.call_id,
            &self.name,
            arguments,
            "completed",
        );
        let mut fields = json!({"output_index":self.index,"item_id":self.id,"call_id":self.call_id,"name":self.name});
        if kind == ToolKind::Custom {
            let input = item["input"].as_str().expect("custom tool input");
            if !input.is_empty() {
                events.push(
                    "response.custom_tool_call_input.delta",
                    json!({"output_index":self.index,"item_id":self.id,"delta":input}),
                );
            }
            fields["input"] = input.into();
            events.push("response.custom_tool_call_input.done", fields);
        } else if kind == ToolKind::Function {
            names.restore(&mut fields);
            fields["arguments"] = arguments.into();
            events.push("response.function_call_arguments.done", fields);
        }
        events.push(
            "response.output_item.done",
            json!({"output_index":self.index,"item":item}),
        );
        output[self.index] = item;
    }
}

pub(in super::super) struct Bridge<'a> {
    model: &'a str,
    names: &'a response_input::ToolNames,
    id: String,
    created_at: i64,
    source_id: Option<String>,
    delivered_sequence: u64,
    events: Events,
    output: Vec<Value>,
    reasoning: Option<Part>,
    text: Option<Part>,
    tools: BTreeMap<u64, Tool>,
    reason: Option<String>,
    usage: Option<Value>,
    remaining: usize,
}
impl<'a> Bridge<'a> {
    pub(in super::super) fn new(
        model: &'a str,
        names: &'a response_input::ToolNames,
        limit: usize,
    ) -> Self {
        Self {
            model,
            names,
            id: generated_id("resp"),
            created_at: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .timestamp(),
            events: Default::default(),
            source_id: None,
            delivered_sequence: 0,
            output: Vec::new(),
            reasoning: None,
            text: None,
            tools: BTreeMap::new(),
            reason: None,
            usage: None,
            remaining: limit,
        }
    }
    fn envelope(&self, status: &str) -> Value {
        json!({"id":self.id,"object":"response","created_at":self.created_at,"model":self.model,"status":status,"output":[]})
    }
    fn reserve(&mut self, n: usize) -> Result<()> {
        self.remaining = self.remaining.checked_sub(n).ok_or_else(upstream)?;
        Ok(())
    }
    fn append(&mut self, reasoning: bool, text: &str) -> Result<()> {
        let opening = if reasoning {
            self.reasoning.is_none()
        } else {
            self.text.is_none()
        };
        self.reserve(text.len() + if opening { 128 } else { 0 })?;
        let part = if reasoning {
            &mut self.reasoning
        } else {
            &mut self.text
        };
        let part = part.get_or_insert_with(|| {
            let index = self.output.len();
            self.output.push(Value::Null);
            Part::open(index, reasoning, &mut self.events)
        });
        if !text.is_empty() {
            part.append(text, &mut self.events);
        }
        Ok(())
    }
    fn close_reasoning(&mut self) {
        if let Some(part) = self.reasoning.take() {
            part.close(&mut self.output, &mut self.events);
        }
    }
    fn tool(&mut self, delta: &Value) -> Result<()> {
        let call_id = delta["id"].as_str().unwrap_or_default();
        let index = match delta.get("index") {
            None | Some(Value::Null) if call_id.is_empty() => {
                self.tools.keys().next_back().copied().unwrap_or(0)
            }
            None | Some(Value::Null) => {
                match self.tools.iter().find(|(_, tool)| tool.call_id == call_id) {
                    Some((&idx, _)) => idx,
                    None => match self.tools.keys().next_back() {
                        Some(last) => last.checked_add(1).ok_or_else(upstream)?,
                        None => 0,
                    },
                }
            }
            Some(n) => n.as_u64().ok_or_else(upstream)?,
        };
        let name = delta["function"]["name"].as_str().unwrap_or_default();
        let arguments = delta["function"]["arguments"].as_str().unwrap_or_default();
        self.reserve(
            arguments.len()
                + name.len()
                + call_id.len()
                + if self.tools.contains_key(&index) {
                    0
                } else {
                    128
                },
        )?;
        let tool = self.tools.entry(index).or_insert_with(|| {
            let index = self.output.len();
            self.output.push(Value::Null);
            Tool {
                index,
                id: generated_id("item"),
                call_id: generated_id("item"),
                name: String::new(),
                arguments: String::new(),
                kind: None,
            }
        });
        if !call_id.is_empty() {
            tool.call_id = call_id.to_owned();
        }
        if !name.is_empty() {
            tool.name = name.to_owned();
        }
        tool.announce(self.names, false, &mut self.events);
        tool.delta(arguments, &mut self.events);
        tool.arguments.push_str(arguments);
        Ok(())
    }
    pub(in super::super) fn chunk(
        &mut self,
        v: &Value,
        tokens: Option<TextTokens>,
    ) -> Result<Vec<u8>> {
        if !v["error"].is_null() {
            return Err(upstream());
        }
        if let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) {
            if self.source_id.as_deref().is_some_and(|prior| prior != id) {
                return Err(upstream());
            }
            if self.events.sequence == 0 {
                self.id = id.to_owned();
            }
            self.source_id.get_or_insert_with(|| id.to_owned());
        }
        if self.events.sequence == 0 {
            self.events.push(
                "response.created",
                json!({"response":self.envelope("in_progress")}),
            );
        }
        for choice in v["choices"].as_array().into_iter().flatten() {
            let delta = &choice["delta"];
            if let Some(s) = delta["reasoning_content"]
                .as_str()
                .or_else(|| delta["reasoning"].as_str())
                .filter(|s| !s.is_empty())
            {
                self.usage = None;
                self.append(true, s)?;
            }
            if let Some(s) = delta["content"].as_str().filter(|s| !s.is_empty()) {
                self.close_reasoning();
                self.usage = None;
                self.append(false, s)?;
            }
            for tool in delta["tool_calls"].as_array().into_iter().flatten() {
                self.close_reasoning();
                self.usage = None;
                self.tool(tool)?;
            }
            if let Some(reason) = choice["finish_reason"].as_str().filter(|s| !s.is_empty()) {
                self.reason = Some(reason.to_owned());
            }
        }
        // A snapshot covers output in its own chunk and earlier chunks only.
        if !v["usage"].is_null() {
            self.usage = Some(public_usage(&v["usage"], tokens.ok_or_else(upstream)?));
        }
        Ok(std::mem::take(&mut self.events.bytes))
    }
    pub(in super::super) fn delivered(&mut self) {
        self.delivered_sequence = self.events.sequence;
    }
    pub(in super::super) fn failure(&mut self, error: &Error) -> Vec<u8> {
        self.events.bytes.clear();
        self.events.sequence = self.delivered_sequence;
        let mut response = self.envelope("failed");
        response["error"] = error.responses_body()["error"].clone();
        self.events
            .push("response.failed", json!({"response":response}));
        std::mem::take(&mut self.events.bytes)
    }
    pub(in super::super) fn finish(&mut self, done: bool) -> Result<Vec<u8>> {
        let usage = self.usage.take().ok_or_else(upstream)?;
        if !done && self.reason.is_none() {
            return Err(upstream());
        }
        self.close_reasoning();
        if self.text.is_none() && self.tools.is_empty() {
            let fallback = self
                .output
                .iter()
                .filter_map(|item| item["summary"][0]["text"].as_str())
                .collect::<String>();
            self.append(
                false,
                if fallback.trim().is_empty() {
                    ""
                } else {
                    &fallback
                },
            )?;
        }
        if let Some(part) = self.text.take() {
            part.close(&mut self.output, &mut self.events);
        }
        for tool in std::mem::take(&mut self.tools).into_values() {
            tool.close(self.names, &mut self.output, &mut self.events);
        }
        let mut response = self.envelope("completed");
        if self.reason.as_deref() == Some("length") {
            response["status"] = "incomplete".into();
            response["incomplete_details"] = json!({"reason":"max_output_tokens"});
        }
        response["output"] = std::mem::take(&mut self.output).into();
        response["usage"] = usage;
        let terminal = if response["status"] == "incomplete" {
            "response.incomplete"
        } else {
            "response.completed"
        };
        self.events.push(terminal, json!({"response":response}));
        self.events.bytes.extend_from_slice(b"data: [DONE]\n\n");
        Ok(std::mem::take(&mut self.events.bytes))
    }
}

#[test]
fn bridge_unindexed_calls_and_truncation_keep_separate_slots() {
    let names = response_input::ToolNames::default();
    let mut bridge = Bridge::new("test", &names, 1 << 16);
    for delta in [
        json!({"id":"a","function":{"name":"first","arguments":"{"}}),
        json!({"id":"b","function":{"name":"second","arguments":"["}}),
        json!({"function":{"arguments":"]"}}),
        json!({"id":"a","function":{"arguments":"}"}}),
    ] {
        assert!(bridge.tool(&delta).is_ok());
    }
    assert_eq!(bridge.tools[&0].arguments, "{}");
    assert_eq!(bridge.tools[&1].arguments, "[]");
    bridge.usage = Some(json!({"input_tokens":1,"output_tokens":1}));
    bridge.reason = Some("length".into());
    let events = String::from_utf8(bridge.finish(true).ok().unwrap()).unwrap();
    assert!(events.contains("response.incomplete"));
    assert!(!events.contains("response.completed"));
}
