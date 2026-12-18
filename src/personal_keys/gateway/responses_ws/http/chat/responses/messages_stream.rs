//! Project native Messages blocks onto Responses items. Consecutive text blocks
//! are separate content parts of the same assistant message.
use super::*;

#[cfg(test)]
mod tests;

pub(in super::super) struct MessagesStream<'a> {
    model: &'a str,
    names: &'a response_input::ToolNames,
    id: String,
    created: i64,
    events: Events,
    sent_sequence: u64,
    output: Vec<Value>,
    item: Value,
    block: Option<(u64, Block)>,
    data: String,
    remaining: usize,
}

#[derive(Clone, Copy)]
enum Block {
    Text,
    Reasoning,
    Tool(ToolKind),
    Ignored,
}

impl<'a> MessagesStream<'a> {
    pub(in super::super) fn new(
        model: &'a str,
        names: &'a response_input::ToolNames,
        limit: usize,
    ) -> Self {
        Self {
            model,
            names,
            id: generated_id("resp"),
            created: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .timestamp(),
            events: Events::default(),
            sent_sequence: 0,
            output: Vec::new(),
            item: Value::Null,
            block: None,
            data: String::new(),
            remaining: limit,
        }
    }

    fn envelope(&self, status: &str) -> Value {
        json!({"id":self.id,"model":self.model,"created_at":self.created,"object":"response","output":[],"status":status})
    }
    fn fields(&self) -> Value {
        json!({"item_id":self.item["id"],"output_index":self.output.len()})
    }
    fn reserve(&mut self, n: usize) -> Result<()> {
        self.remaining = self.remaining.checked_sub(n).ok_or_else(|| {
            Error::new(
                502,
                "response_too_large",
                "Upstream stream exceeded response size limit",
            )
        })?;
        Ok(())
    }
    fn add_item(&mut self, item: Value) {
        self.events.push(
            "response.output_item.added",
            json!({"output_index":self.output.len(),"item":item}),
        );
        self.item = item;
    }
    fn close_item(&mut self) {
        if self.item.is_null() {
            return;
        }
        let mut item = self.item.take();
        item["status"] = "completed".into();
        self.events.push(
            "response.output_item.done",
            json!({"output_index":self.output.len(),"item":item}),
        );
        self.output.push(item);
    }

    fn part_fields(&self) -> Value {
        let mut fields = self.fields();
        fields["content_index"] = self.item["content"]
            .as_array()
            .expect("message parts")
            .len()
            .into();
        fields
    }
    fn tool_fields(&self) -> Value {
        let mut fields = self.fields();
        for key in ["call_id", "name"] {
            if let Some(v) = self.item[key].as_str().filter(|s| !s.is_empty()) {
                fields[key] = v.into();
            }
        }
        fields
    }
    fn text_part(text: &str) -> Value {
        json!({"type":"output_text","text":text,"annotations":[],"logprobs":[]})
    }

    fn close_block(&mut self) {
        let Some((_, kind)) = self.block.take() else {
            return;
        };
        let data = std::mem::take(&mut self.data);
        match kind {
            Block::Text => {
                let mut fields = self.part_fields();
                fields["text"] = data.as_str().into();
                self.events.push("response.output_text.done", fields);
                let mut fields = self.part_fields();
                let part = Self::text_part(&data);
                fields["part"] = part.clone();
                self.events.push("response.content_part.done", fields);
                self.item["content"]
                    .as_array_mut()
                    .expect("message parts")
                    .push(part);
            }
            Block::Reasoning => {
                let mut fields = self.fields();
                fields["summary_index"] = 0.into();
                fields["text"] = "".into();
                self.events
                    .push("response.reasoning_summary_text.done", fields);
                if !data.is_empty() {
                    self.item["summary"] = json!([{"type":"summary_text","text":data}]);
                }
                self.close_item();
            }
            Block::Tool(kind) => {
                let mut fields = self.tool_fields();
                match kind {
                    ToolKind::Function => {
                        fields["arguments"] = data.as_str().into();
                        self.events
                            .push("response.function_call_arguments.done", fields);
                        self.item["arguments"] = if data.is_empty() {
                            "{}".into()
                        } else {
                            data.into()
                        };
                    }
                    ToolKind::Custom => {
                        let input = custom_input(&data);
                        if !input.is_empty() {
                            let mut delta = self.fields();
                            delta["delta"] = input.as_str().into();
                            self.events
                                .push("response.custom_tool_call_input.delta", delta);
                        }
                        fields["input"] = input.as_str().into();
                        self.events
                            .push("response.custom_tool_call_input.done", fields);
                        self.item["input"] = input.into();
                    }
                    ToolKind::Search => {
                        self.item["arguments"] = search_arguments(&data);
                    }
                }
                self.close_item();
            }
            Block::Ignored => (),
        }
    }

    fn open(&mut self, index: u64, b: &Value) -> Result<()> {
        self.reserve(256)?;
        self.close_block();
        let kind = match b["type"].as_str() {
            Some("text") => {
                if self.item["type"] != "message" {
                    self.close_item();
                    self.add_item(json!({"id":generated_id("item"),"type":"message","role":"assistant","status":"in_progress","content":[]}));
                }
                let mut fields = self.part_fields();
                fields["part"] = Self::text_part("");
                self.events.push("response.content_part.added", fields);
                Block::Text
            }
            Some("thinking" | "redacted_thinking") => {
                self.close_item();
                self.add_item(json!({"id":generated_id("item"),"type":"reasoning","summary":[]}));
                Block::Reasoning
            }
            Some("tool_use") => {
                self.close_item();
                let name = b["name"].as_str().unwrap_or_default();
                let id = b["id"].as_str().unwrap_or_default();
                self.reserve(name.len() + id.len())?;
                let kind = ToolKind::declared(self.names, name);
                self.add_item(kind.item(
                    self.names,
                    &generated_id("item"),
                    id,
                    name,
                    "",
                    "in_progress",
                ));
                Block::Tool(kind)
            }
            Some(_) => Block::Ignored,
            None => return Err(upstream()),
        };
        self.block = Some((index, kind));
        // Some providers send the whole initial block instead of a later delta.
        match kind {
            Block::Reasoning => self.append(kind, b["thinking"].as_str().unwrap_or_default()),
            Block::Text => self.append(kind, b["text"].as_str().unwrap_or_default()),
            Block::Tool(_) if b["input"].as_object().is_some_and(|o| !o.is_empty()) => {
                self.append(kind, &b["input"].to_string())
            }
            _ => Ok(()),
        }
    }

    fn append(&mut self, kind: Block, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.reserve(text.len())?;
        self.data.push_str(text);
        let (event, mut fields) = match kind {
            Block::Text => ("response.output_text.delta", self.part_fields()),
            Block::Reasoning => {
                let mut f = self.fields();
                f["summary_index"] = 0.into();
                ("response.reasoning_summary_text.delta", f)
            }
            Block::Tool(ToolKind::Function) => {
                ("response.function_call_arguments.delta", self.tool_fields())
            }
            _ => return Ok(()),
        };
        fields["delta"] = text.into();
        self.events.push(event, fields);
        Ok(())
    }

    pub(in super::super) fn accept(&mut self, v: &Value) -> Result<Vec<u8>> {
        match v["type"].as_str() {
            Some("message_start") => {
                if let Some(id) = v["message"]["id"].as_str().filter(|s| !s.is_empty()) {
                    self.id = id.into();
                }
                self.events.push(
                    "response.created",
                    json!({"response":self.envelope("in_progress")}),
                );
            }
            Some("content_block_start") => self.open(
                v["index"].as_u64().ok_or_else(upstream)?,
                &v["content_block"],
            )?,
            Some("content_block_delta" | "content_block_stop") => {
                let (index, kind) = self.block.ok_or_else(upstream)?;
                if Some(index) != v["index"].as_u64() {
                    return Err(upstream());
                }
                if v["type"] == "content_block_stop" {
                    self.close_block();
                } else {
                    let delta = &v["delta"];
                    let key = match (kind, delta["type"].as_str()) {
                        (Block::Text, Some("text_delta")) => Some("text"),
                        (Block::Reasoning, Some("thinking_delta")) => Some("thinking"),
                        (Block::Tool(_), Some("input_json_delta")) => Some("partial_json"),
                        _ => None,
                    };
                    if let Some(key) = key {
                        self.append(kind, delta[key].as_str().ok_or_else(upstream)?)?;
                    }
                }
            }
            _ => (),
        }
        self.sent_sequence = self.events.sequence;
        Ok(std::mem::take(&mut self.events.bytes))
    }

    pub(in super::super) fn finish(&mut self, verified: &Value, tokens: TextTokens) -> Vec<u8> {
        self.close_block();
        self.close_item();
        let incomplete = verified["status"] == "incomplete";
        let mut response = self.envelope(if incomplete {
            "incomplete"
        } else {
            "completed"
        });
        if incomplete {
            response["incomplete_details"] = verified["incomplete_details"].clone();
        }
        response["output"] = std::mem::take(&mut self.output).into();
        response["usage"] = messages_usage(tokens);
        self.events.push(
            if incomplete {
                "response.incomplete"
            } else {
                "response.completed"
            },
            json!({"response":response}),
        );
        std::mem::take(&mut self.events.bytes)
    }
    pub(in super::super) fn failure(&mut self, error: &Error) -> Vec<u8> {
        self.events.bytes.clear();
        self.events.sequence = self.sent_sequence;
        let mut response = self.envelope("failed");
        response["error"] = json!({"code":error.1,"message":error.2});
        self.events
            .push("response.failed", json!({"response":response}));
        std::mem::take(&mut self.events.bytes)
    }
}
