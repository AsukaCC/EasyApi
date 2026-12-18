use super::super::chat_bridge::Chunks;
use super::*;

#[derive(Default)]
pub(in super::super) struct Events {
    id: Option<String>,
    usage: Value,
    stop: Option<String>,
    pub(in super::super) stopped: bool,
    pub(in super::super) current_output_usage: bool,
    output: Vec<Value>,
    current: Option<Block>,
}
struct Block {
    index: u64,
    kind: String,
    item: Value,
    text: String,
}

fn counter(obj: &Value, key: &str) -> Result<u64> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(n) => n.as_u64().ok_or_else(upstream),
    }
}

fn usage(u: &Value) -> Result<Value> {
    let uncached = counter(u, "input_tokens")?;
    let output = counter(u, "output_tokens")?;
    let cached = match counter(u, "cache_read_input_tokens")? {
        0 => counter(u, "cached_tokens")?,
        n => n,
    };
    let mut write = counter(u, "cache_creation_input_tokens")?;
    if write == 0 {
        let pair = &u["cache_creation"];
        write = counter(pair, "ephemeral_5m_input_tokens")?
            .checked_add(counter(pair, "ephemeral_1h_input_tokens")?)
            .ok_or_else(upstream)?;
    }
    let input = uncached
        .checked_add(cached)
        .and_then(|n| n.checked_add(write))
        .ok_or_else(upstream)?;
    let mut result = json!({"input_tokens":input,"output_tokens":output,"input_tokens_details":{"cached_tokens":cached},"cache_creation_input_tokens":write});
    if let Some(n) = u["output_tokens_details"]["thinking_tokens"]
        .as_u64()
        .map(|n| n.min(output))
        .filter(|n| *n > 0)
    {
        result["output_tokens_details"] = json!({"reasoning_tokens":n});
    }
    Ok(result)
}

impl Events {
    pub(in super::super) fn buffered_message(v: &Value) -> Result<Self> {
        let id = v["id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(upstream)?;
        let reason = v["stop_reason"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(upstream)?;
        if v["type"] != "message" || !v["content"].is_array() {
            return Err(upstream());
        }
        let mut events = Self {
            id: Some(id.to_owned()),
            stop: Some(reason.to_owned()),
            stopped: true,
            ..Default::default()
        };
        events.observe_usage(&v["usage"])?;
        Ok(events)
    }
    fn observe_usage(&mut self, usage: &Value) -> Result<()> {
        let fields = usage.as_object().ok_or_else(upstream)?;
        messages::validate_text_usage(fields, u32::MAX.into(), None)?;
        // Ancillary fields can vary by chunk. Accumulate only the accounting counters.
        let mut patch = Map::new();
        for key in [
            "input_tokens",
            "output_tokens",
            "cache_read_input_tokens",
            "cached_tokens",
            "cache_creation_input_tokens",
        ] {
            if let Some(n) = fields.get(key) {
                n.as_u64().ok_or_else(upstream)?;
                patch.insert(key.into(), n.clone());
            }
        }
        for key in ["ephemeral_5m_input_tokens", "ephemeral_1h_input_tokens"] {
            if let Some(n) = usage["cache_creation"].get(key) {
                patch.entry("cache_creation").or_insert_with(|| json!({}))[key] = n.clone();
            }
        }
        if let Some(details) = fields
            .get("output_tokens_details")
            .filter(|v| v.is_object())
        {
            patch.insert("output_tokens_details".into(), details.clone());
        }
        self.current_output_usage |= patch.contains_key("output_tokens");
        messages::stream::merge_usage(&mut self.usage, &patch.into())
    }
    fn finish_block(&mut self, buffered: bool) {
        let Some(block) = self.current.take() else {
            return;
        };
        if !buffered {
            return;
        }
        let item = match block.kind.as_str() {
            "text" => {
                json!({"type":"message","content":[{"type":"output_text","text":block.text}]})
            }
            "thinking" => {
                json!({"type":"reasoning","summary":[{"type":"summary_text","text":block.text}]})
            }
            "tool_use" => {
                let mut item = block.item;
                item["arguments"] = if block.text.is_empty() {
                    "{}".into()
                } else {
                    block.text.into()
                };
                item
            }
            _ => return,
        };
        self.output.push(item);
    }

    /// Accounting continues through the terminal event even after the client drops the stream.
    pub(in super::super) fn observe(&mut self, v: &Value) -> Result<()> {
        match v["type"].as_str().ok_or_else(upstream)? {
            "message_start" if self.id.is_none() && v["message"].is_object() => {
                self.id = Some(v["message"]["id"].as_str().unwrap_or_default().into());
                if let Some(u) = v["message"].get("usage").filter(|u| !u.is_null()) {
                    self.observe_usage(u)?;
                }
            }
            "ping" => (),
            _ if self.id.is_none() => return Err(upstream()),
            "content_block_start" | "content_block_delta" => self.current_output_usage = false,
            "message_delta" => {
                if let Some(reason) = v["delta"]["stop_reason"].as_str().filter(|s| !s.is_empty()) {
                    self.stop = Some(reason.into());
                }
                if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
                    self.observe_usage(u)?;
                }
            }
            "message_stop" => self.stopped = true,
            "message_start" | "error" => return Err(upstream()),
            _ => (),
        }
        Ok(())
    }
    pub(in super::super) fn terminal(&self) -> bool {
        self.stopped || self.stop.is_some()
    }

    // Returns only client-visible deltas. Buffered callers retain the text for the final completion.
    pub(in super::super) fn accept(
        &mut self,
        v: &Value,
        mut chunks: Option<&mut Chunks>,
    ) -> Result<Vec<u8>> {
        self.observe(v)?;
        let buffered = chunks.is_none();
        let mut bytes = Vec::new();
        let mut emit = |event: Value| {
            if let Some(c) = chunks.as_deref_mut() {
                bytes.extend(c.encode(&event, false));
            }
        };
        let kind = v["type"].as_str().ok_or_else(upstream)?;
        match kind {
            "message_start" => {
                emit(json!({"type":"response.created","response":{"id":v["message"]["id"]}}))
            }
            "content_block_start" => {
                self.finish_block(buffered);
                let b = &v["content_block"];
                let kind = b["type"].as_str().ok_or_else(upstream)?;
                let index = v["index"].as_u64().ok_or_else(upstream)?;
                let item = if kind == "tool_use" {
                    json!({"type":"function_call","call_id":b["id"],"name":b["name"]})
                } else {
                    Value::Null
                };
                let seed = match kind {
                    "tool_use" => {
                        emit(
                            json!({"type":"response.output_item.added","output_index":index,"item":item}),
                        );
                        if b["input"].is_object() && !b["input"].as_object().unwrap().is_empty() {
                            b["input"].to_string()
                        } else {
                            String::new()
                        }
                    }
                    "text" | "thinking" => b[kind].as_str().unwrap_or_default().to_owned(),
                    _ => String::new(),
                };
                if !buffered && !seed.is_empty() {
                    let event = match kind {
                        "tool_use" => "response.function_call_arguments.delta",
                        "thinking" => "response.reasoning_summary_text.delta",
                        _ => "response.output_text.delta",
                    };
                    emit(json!({"type":event,"output_index":index,"delta":seed}));
                }
                self.current = Some(Block {
                    index,
                    kind: kind.into(),
                    item,
                    text: if buffered { seed } else { String::new() },
                });
            }
            "content_block_delta" => {
                let b = self.current.as_mut().ok_or_else(upstream)?;
                if v["index"].as_u64() != Some(b.index) {
                    return Err(upstream());
                }
                let delta = &v["delta"];
                let mapping = match (delta["type"].as_str(), b.kind.as_str()) {
                    (Some("text_delta"), "text") => Some(("response.output_text.delta", "text")),
                    (Some("thinking_delta"), "thinking") => {
                        Some(("response.reasoning_summary_text.delta", "thinking"))
                    }
                    (Some("input_json_delta"), "tool_use") => {
                        Some(("response.function_call_arguments.delta", "partial_json"))
                    }
                    _ => None,
                };
                if let Some((event, key)) = mapping {
                    let part = delta[key].as_str().ok_or_else(upstream)?;
                    if buffered {
                        b.text.push_str(part);
                    }
                    emit(json!({"type":event,"output_index":b.index,"delta":part}));
                }
            }
            "content_block_stop" => self.finish_block(buffered),
            _ => (),
        }
        Ok(bytes)
    }
    pub(in super::super) fn finish(
        mut self,
        buffered: bool,
        limits: crate::personal_keys::gateway::tariff::Limits,
        max: u64,
    ) -> Result<(Value, crate::personal_keys::gateway::TextTokens)> {
        if self.id.is_none() || !self.terminal() {
            return Err(upstream());
        }
        self.finish_block(buffered);
        let mut result = json!({"id":self.id,"output":self.output,"status":"completed","usage":usage(&self.usage)?});
        if self.stop.as_deref() == Some("max_tokens") {
            result["status"] = "incomplete".into();
            result["incomplete_details"] = json!({"reason":"max_output_tokens"});
        }
        if self.usage.get("input_tokens").is_none() || self.usage.get("output_tokens").is_none() {
            return Err(upstream());
        }
        let mut tokens = super::super::super::text_usage::parse(&result["usage"], limits, max)
            .ok_or_else(upstream)?;
        let bucket = |key| -> Result<u32> {
            let n = counter(&self.usage["cache_creation"], key)?;
            if n > limits.input {
                return Err(upstream());
            }
            n.try_into().map_err(|_| upstream())
        };
        tokens.writes.five_minute = bucket("ephemeral_5m_input_tokens")?;
        tokens.writes.one_hour = bucket("ephemeral_1h_input_tokens")?;
        Ok((result, tokens))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personal_keys::gateway::tariff::Limits;

    const LIMITS: Limits = Limits {
        input: 100,
        output: 20,
        context: Some(100),
    };

    fn start(usage: Value) -> Events {
        let mut events = Events::default();
        assert!(
            events
                .accept(
                    &json!({"type":"message_start","message":{"id":"msg_test","usage":usage}}),
                    None
                )
                .is_ok()
        );
        events
    }

    #[test]
    fn sparse_deltas_keep_raw_ttl_and_buffer_tool_arguments() {
        let mut e = start(
            json!({"input_tokens":1,"cache_creation_input_tokens":4,"cache_creation":{"ephemeral_5m_input_tokens":2}}),
        );
        for v in [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_test","name":"search","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"a\":"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"1}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":1,"cache_creation_input_tokens":0,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":6}}}),
        ] {
            assert!(e.accept(&v, None).is_ok());
        }
        let (response, tokens) = e.finish(true, LIMITS, 20).ok().unwrap();
        assert_eq!(response["output"][0]["arguments"], r#"{"a":1}"#);
        assert_eq!(
            (
                tokens.input,
                tokens.output,
                tokens.writes.total,
                tokens.writes.five_minute,
                tokens.writes.one_hour
            ),
            (1, 1, 4, 2, 6)
        );
    }

    #[test]
    fn settlement_requires_terminal_evidence_and_bounded_usage() {
        let valid = json!({"input_tokens":4,"output_tokens":1});
        assert!(start(valid).finish(true, LIMITS, 20).is_err());
        for usage in [
            json!({"input_tokens":4}),
            json!({"input_tokens":4,"output_tokens":1,"cache_creation_input_tokens":1,"cache_creation":{"ephemeral_1h_input_tokens":101}}),
        ] {
            let mut events = start(usage);
            assert!(events.accept(&json!({"type":"message_stop"}), None).is_ok());
            assert!(events.finish(true, LIMITS, 20).is_err());
        }
    }
}

#[test]
fn thinking_counts_are_bounded_and_preserved_across_sparse_frames() {
    for (n, expected) in [(-1, None), (0, None), (2, Some(2)), (9, Some(5))] {
        let mut state = Events::default();
        assert!(
            state
                .observe_usage(
                    &json!({"input_tokens":7,"output_tokens_details":{"thinking_tokens":n}})
                )
                .is_ok()
        );
        assert!(state.observe_usage(&json!({"output_tokens":5})).is_ok());
        let v = usage(&state.usage).ok().unwrap();
        assert_eq!(
            v["output_tokens_details"]["reasoning_tokens"].as_u64(),
            expected
        );
        assert_eq!(v["output_tokens"], 5);
    }
}
