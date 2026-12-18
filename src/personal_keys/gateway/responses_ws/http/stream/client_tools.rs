//! Per-attempt transformation of native Responses SSE after observing upstream usage.
use super::super::response_input::{ToolNames, custom_input};
use super::{Result, upstream};
use serde_json::{Value, json};
use std::collections::HashMap;

struct Call {
    id: String,
    client_id: String,
    call_id: String,
    name: String,
    arguments: String,
}
impl Call {
    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.id.len()
            + self.client_id.len()
            + self.call_id.len()
            + self.name.len()
            + self.arguments.len()
    }
}

pub(in crate::personal_keys::gateway::responses_ws) struct Restorer<'a> {
    pub(super) names: &'a ToolNames,
    calls: HashMap<u64, Call>,
    remaining: usize,
    pub(super) next: Option<i64>,
}

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

impl<'a> Restorer<'a> {
    pub(in crate::personal_keys::gateway::responses_ws) fn new(
        names: &'a ToolNames,
        limit: usize,
    ) -> Self {
        Self {
            names,
            calls: HashMap::new(),
            remaining: limit,
            next: None,
        }
    }

    fn lookup(&self, event: &Value) -> Option<u64> {
        let id = field(event, "item_id");
        let call_id = field(event, "call_id");
        let name = field(event, "name");
        let matches = |call: &Call| {
            (id.is_empty() || id == call.id)
                && (call_id.is_empty() || call_id == call.call_id)
                && (name.is_empty() || name == call.name)
        };
        if let Some(index) = event["output_index"].as_u64() {
            return self.calls.get(&index).filter(|c| matches(c)).map(|_| index);
        }
        let mut found = self.calls.iter().filter(|(_, c)| matches(c));
        let (&index, _) = found.next()?;
        found.next().is_none().then_some(index)
    }

    fn item(&mut self, event: &mut Value, added: bool) -> Result<bool> {
        let item = &event["item"];
        if item["type"] != "function_call" {
            return Ok(false);
        }
        let name = field(item, "name").trim();
        if !(self.names.custom.contains(name) || self.names.search && name == "tool_search") {
            return Ok(self.names.restore_payload(&mut event["item"]));
        }
        let index = event["output_index"].as_u64().unwrap_or(0);
        let old = self.calls.remove(&index);
        if let Some(ref call) = old {
            self.remaining += call.bytes();
        }
        let args = field(item, "arguments");
        let id = field(item, "id").to_owned();
        let call_id = field(item, "call_id").to_owned();
        let name = name.to_owned();
        let mut args = if args.is_empty() && !added {
            old.filter(|c| {
                (id.is_empty() || c.id == id)
                    && (call_id.is_empty() || c.call_id == call_id)
                    && name == c.name
            })
            .map(|c| c.arguments)
            .unwrap_or_default()
        } else {
            args.to_owned()
        };
        let item = &mut event["item"];
        item["arguments"] = if added {
            String::new()
        } else {
            std::mem::take(&mut args)
        }
        .into();
        self.names.restore_payload(item);
        if added {
            let call = Call {
                id,
                call_id,
                name,
                client_id: field(item, "id").to_owned(),
                arguments: args,
            };
            self.remaining = self
                .remaining
                .checked_sub(call.bytes())
                .ok_or_else(upstream)?;
            self.calls.insert(index, call);
        }
        Ok(true)
    }

    fn arguments(&mut self, event: &Value, index: u64, done: bool) -> Result<Vec<Value>> {
        let call = self
            .calls
            .get_mut(&index)
            .expect("matched active tool call");
        let text = field(event, if done { "arguments" } else { "delta" });
        if !text.is_empty() {
            if done {
                self.remaining += call.arguments.len();
                call.arguments = String::new();
            }
            self.remaining = self
                .remaining
                .checked_sub(text.len())
                .ok_or_else(upstream)?;
            call.arguments.push_str(text);
        }
        if !done || !self.names.custom.contains(&call.name) {
            return Ok(Vec::new());
        }
        let input = custom_input(&call.arguments);
        let mut base = json!({"output_index":index});
        if !call.client_id.is_empty() {
            base["item_id"] = call.client_id.as_str().into();
        }
        let mut events = Vec::new();
        if !input.is_empty() {
            let mut delta = base.clone();
            delta["type"] = "response.custom_tool_call_input.delta".into();
            delta["delta"] = input.as_str().into();
            events.push(delta);
        }
        base["type"] = "response.custom_tool_call_input.done".into();
        if !call.call_id.is_empty() {
            base["call_id"] = call.call_id.as_str().into();
        }
        base["name"] = call.name.as_str().into();
        base["input"] = input.into();
        events.push(base);
        Ok(events)
    }

    // None preserves the existing frame. An empty vector suppresses a proxy event.
    pub(in crate::personal_keys::gateway::responses_ws) fn restore(
        &mut self,
        event: &mut Value,
        dirty: bool,
        terminal: bool,
    ) -> Result<Option<Vec<Value>>> {
        if self.names.native_oauth_namespaces {
            let restored = self.names.restore_payload(event);
            return Ok((dirty || restored).then(|| vec![event.take()]));
        }
        let sequence = event["sequence_number"].as_i64().unwrap_or_default();
        let mut next = self.next.unwrap_or(sequence);
        let mut changed = dirty;
        let kind = field(event, "type");
        let output = match kind {
            "response.output_item.added" | "response.output_item.done" => {
                let added = kind.ends_with(".added");
                changed |= self.item(event, added)?;
                None
            }
            "response.function_call_arguments.delta" | "response.function_call_arguments.done" => {
                if let Some(index) = self.lookup(event) {
                    Some(self.arguments(event, index, kind.ends_with(".done"))?)
                } else {
                    if let Some((_, name)) = self.names.namespaces.get(field(event, "name").trim())
                    {
                        event["name"] = name.as_str().into();
                        changed = true;
                    }
                    None
                }
            }
            _ if terminal => {
                changed |= self.names.restore_payload(event);
                None
            }
            _ => None,
        };
        if output.is_none() && !changed && sequence == next {
            self.next = Some(next.checked_add(1).ok_or_else(upstream)?);
            return Ok(None);
        }
        let mut out = output.unwrap_or_else(|| vec![event.take()]);
        for e in &mut out {
            e["sequence_number"] = next.into();
            next = next.checked_add(1).ok_or_else(upstream)?;
        }
        self.next = Some(next);
        Ok(Some(out))
    }
}
