//! Present Chat Completions replies to Anthropic Messages clients.
use super::*;
use std::collections::BTreeMap;

fn id(raw: &Value) -> String {
    raw.as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| responses::generated_id("resp"))
}
pub(in super::super) fn call_id(id: &str) -> &str {
    id.strip_prefix("fc_")
        .filter(|s| s.starts_with("toolu_") || s.starts_with("call_"))
        .unwrap_or(id)
}
fn reasoning(value: &Value) -> &str {
    ["reasoning_content", "reasoning"]
        .iter()
        .find_map(|k| value[k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}
fn stop(reason: &str, tools: bool) -> &'static str {
    match reason {
        "length" => "max_tokens",
        "tool_calls" => "tool_use",
        _ if tools => "tool_use",
        _ => "end_turn",
    }
}
// The public Messages usage comes from the typed Chat token details in upstream.
// Billing separately recognizes provider-specific cache counters in Receipt::observe.
fn public_usage(value: &Value) -> Value {
    let count = |v: &Value| v.as_u64().unwrap_or_default();
    let cache = &value["prompt_tokens_details"];
    let read = count(&cache["cached_tokens"]);
    let write = match count(&cache["cache_write_tokens"]) {
        0 => count(&cache["cache_creation_tokens"]),
        n => n,
    };
    json!({"input_tokens":count(&value["prompt_tokens"]).saturating_sub(read).saturating_sub(write),
        "output_tokens":count(&value["completion_tokens"]),"cache_creation_input_tokens":write,"cache_read_input_tokens":read})
}
pub(super) fn completion(reply: &Value, model: &str) -> Result<Value> {
    let choice = &reply["choices"][0];
    let msg = &choice["message"];
    let mut blocks = Vec::new();
    let thought = reasoning(msg);
    if !thought.is_empty() {
        blocks.push(json!({"type":"thinking","thinking":thought}));
    }
    let calls = msg["tool_calls"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let text = responses::message_text(&msg["content"]);
    if !text.is_empty() || calls.is_empty() {
        blocks.push(json!({"type":"text","text":if text.is_empty() && !thought.trim().is_empty() {thought} else {&text}}));
    }
    for call in calls {
        let f = &call["function"];
        let args = tool_input(f["name"].as_str().unwrap_or_default(), &f["arguments"])?;
        blocks.push(json!({"type":"tool_use","name":f["name"],"id":call_id(call["id"].as_str().unwrap_or_default()),"input":args}));
    }
    Ok(
        json!({"id":id(&reply["id"]),"type":"message","role":"assistant","model":model,"content":blocks,
        "stop_reason":stop(choice["finish_reason"].as_str().unwrap_or_default(),!calls.is_empty()),"usage":public_usage(&reply["usage"])}),
    )
}
pub(in super::super) fn tool_input(name: &str, raw: &Value) -> Result<Value> {
    let mut args = match raw.as_str().map(str::trim) {
        None | Some("") => json!({}),
        Some(s) => serde_json::from_str(s).map_err(|_| upstream())?,
    };
    if name == "Read"
        && args["pages"] == ""
        && let Some(obj) = args.as_object_mut()
    {
        obj.remove("pages");
    }
    Ok(args)
}
pub(in super::super) fn emit(bytes: &mut Vec<u8>, event: Value) {
    let kind = event["type"].as_str().expect("event type");
    bytes.extend_from_slice(b"event: ");
    bytes.extend_from_slice(kind.as_bytes());
    bytes.extend_from_slice(b"\ndata: ");
    serde_json::to_writer(&mut *bytes, &event).expect("JSON");
    bytes.extend_from_slice(b"\n\n");
}
pub(in super::super) fn end(bytes: &mut Vec<u8>, index: usize) {
    emit(bytes, json!({"type":"content_block_stop","index":index}));
}
pub(in super::super) fn arguments(bytes: &mut Vec<u8>, index: usize, value: &str) {
    emit(
        bytes,
        json!({"type":"content_block_delta","index":index,"delta":{"type":"input_json_delta","partial_json":value}}),
    );
}

#[derive(Default)]
struct Tool {
    id: String,
    block: Option<usize>,
    pending: String,
    had_args: bool,
}
impl Tool {
    fn announce(&mut self, bytes: &mut Vec<u8>, next: &mut usize, name: &str) {
        let index = *next;
        *next += 1;
        self.block = Some(index);
        if self.id.is_empty() {
            self.id = responses::generated_id("item");
        }
        emit(
            bytes,
            json!({"type":"content_block_start","index":index,"content_block":{
                "type":"tool_use","id":call_id(&self.id),"name":name,"input":{}
            }}),
        );
        if !self.pending.is_empty() {
            arguments(bytes, index, &self.pending);
            self.pending = String::new();
        }
    }
}

pub(super) struct Stream {
    model: String,
    started: bool,
    next: usize,
    prose: Option<(&'static str, usize)>,
    tools: BTreeMap<u64, Tool>,
    finish: Option<String>,
    usage: Option<Value>,
    remaining: usize,
}
impl Stream {
    pub(super) fn new(model: &str, limit: usize) -> Self {
        Self {
            model: model.into(),
            started: false,
            next: 0,
            prose: None,
            tools: BTreeMap::new(),
            finish: None,
            usage: None,
            remaining: limit,
        }
    }
    fn start(&mut self, bytes: &mut Vec<u8>, raw_id: &Value) {
        if !self.started {
            emit(
                bytes,
                json!({"type":"message_start","message":{"type":"message","role":"assistant","id":id(raw_id),"model":self.model,"content":[],"stop_reason":null,"usage":public_usage(&Value::Null)}}),
            );
            self.started = true;
        }
    }
    fn close_prose(&mut self, bytes: &mut Vec<u8>) {
        if let Some((_, index)) = self.prose.take() {
            end(bytes, index);
        }
    }
    fn prose(&mut self, bytes: &mut Vec<u8>, kind: &'static str, text: &str) {
        if text.is_empty() {
            return;
        }
        self.usage = None;
        let index = match self.prose {
            Some((k, i)) if k == kind => i,
            _ => {
                self.close_prose(bytes);
                let index = self.next;
                self.next += 1;
                self.prose = Some((kind, index));
                emit(
                    bytes,
                    json!({"type":"content_block_start","index":index,"content_block":{"type":kind,(kind):""}}),
                );
                index
            }
        };
        emit(
            bytes,
            json!({"type":"content_block_delta","index":index,"delta":{"type":format!("{kind}_delta"),(kind):text}}),
        );
    }
    fn tool(&mut self, bytes: &mut Vec<u8>, delta: &Value) -> Result<()> {
        self.close_prose(bytes);
        self.usage = None;
        let index = delta["index"].as_u64().unwrap_or(0);
        let new = !self.tools.contains_key(&index);
        let t = self.tools.entry(index).or_default();
        if new {
            self.remaining = self
                .remaining
                .checked_sub(std::mem::size_of::<Tool>())
                .ok_or_else(upstream)?;
        }
        let args = delta["function"]["arguments"].as_str().unwrap_or_default();
        if t.block.is_none() {
            if let Some(id) = delta["id"].as_str().filter(|s| !s.is_empty()) {
                self.remaining = self
                    .remaining
                    .saturating_add(t.id.len())
                    .checked_sub(id.len())
                    .ok_or_else(upstream)?;
                id.clone_into(&mut t.id);
            }
            if let Some(name) = delta["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                self.remaining += t.pending.len();
                t.announce(bytes, &mut self.next, name);
            }
        }
        if !args.is_empty() {
            t.had_args = true;
            if let Some(block) = t.block {
                arguments(bytes, block, args);
            } else {
                self.remaining = self
                    .remaining
                    .checked_sub(args.len())
                    .ok_or_else(upstream)?;
                t.pending.push_str(args);
            }
        }
        Ok(())
    }
    pub(super) fn chunk(&mut self, v: &Value) -> Result<Vec<u8>> {
        if !v["error"].is_null() {
            return Err(upstream());
        }
        let mut bytes = Vec::new();
        self.start(&mut bytes, &v["id"]);
        for choice in v["choices"].as_array().into_iter().flatten() {
            let d = &choice["delta"];
            self.prose(&mut bytes, "thinking", reasoning(d));
            self.prose(
                &mut bytes,
                "text",
                d["content"].as_str().unwrap_or_default(),
            );
            for call in d["tool_calls"].as_array().into_iter().flatten() {
                self.tool(&mut bytes, call)?;
            }
            if let Some(reason) = choice["finish_reason"].as_str().filter(|s| !s.is_empty()) {
                self.finish = Some(stop(reason, !self.tools.is_empty()).into());
            }
        }
        if v["usage"].is_object() {
            self.usage = Some(public_usage(&v["usage"]));
        }
        Ok(bytes)
    }
    pub(super) fn finish(mut self, done: bool, tokens: Option<TextTokens>) -> Result<Vec<u8>> {
        if tokens.is_none() || !done && self.finish.is_none() {
            return Err(upstream());
        }
        let mut bytes = Vec::new();
        self.close_prose(&mut bytes);
        let has_tools = !self.tools.is_empty();
        for t in self.tools.values_mut() {
            if t.block.is_none() {
                t.announce(&mut bytes, &mut self.next, "");
            }
            let index = t.block.expect("announced");
            if !t.had_args {
                arguments(&mut bytes, index, "{}");
            }
            end(&mut bytes, index);
        }
        emit(
            &mut bytes,
            json!({"type":"message_delta","delta":{"stop_reason":self.finish.as_deref().unwrap_or_else(||stop("",has_tools))},"usage":self.usage.ok_or_else(upstream)?}),
        );
        emit(&mut bytes, json!({"type":"message_stop"}));
        Ok(bytes)
    }
}
