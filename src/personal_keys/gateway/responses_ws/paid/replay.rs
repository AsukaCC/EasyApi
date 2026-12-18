//! Replay state belongs to one downstream session, never to an idle pooled socket.
use super::{Anchor, Map, Result, Turn, Value, client_tools};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Default)]
pub(in super::super) struct Replay {
    items: Vec<Box<str>>,
    has_tool_output: bool,
    input_present: bool,
    parameters: Option<[u8; 32]>,
}

fn signature(mut fields: Map<String, Value>, store_present: bool) -> Result<[u8; 32]> {
    // Compare the client field presence even when the outgoing payload defaults store to false.
    if !store_present {
        fields.remove("store");
    }
    fields.remove("client_metadata");
    fields.remove("stream_options");
    if fields.get("generate").is_some_and(|v| v == false) {
        fields.remove("generate");
    }
    let mut parameters = Value::Object(fields);
    parameters.sort_all_objects();
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, &parameters)?;
    Ok(digest.finalize().into())
}

fn canonical_item(item: &Value) -> Result<Box<str>> {
    let mut item = item.clone();
    item.sort_all_objects();
    Ok(serde_json::to_string(&item)?.into_boxed_str())
}

impl Replay {
    pub(in super::super) fn warmup(
        fields: &Map<String, Value>,
        store_present: bool,
    ) -> Result<Self> {
        let mut fields = fields.clone();
        let input_present = fields.remove("input").is_some();
        fields.insert("stream".into(), Value::Bool(true));
        Ok(Self {
            input_present,
            parameters: Some(signature(fields, store_present)?),
            ..Self::default()
        })
    }

    pub(in super::super) fn strip_encrypted(
        &mut self,
        turn: &mut Turn,
        known: &HashSet<super::super::http::encrypted::Hash>,
    ) -> Result<()> {
        use super::super::http::encrypted::stripped;
        if let Some(filtered) = turn.input.as_ref().and_then(|v| stripped(v, Some(known))) {
            turn.input = (!filtered.is_null()).then_some(filtered);
        }
        for item in &mut self.items {
            // Stored items are canonical JSON, including the spelling of their field names.
            if item.contains("\"encrypted_content\"")
                && let Some(filtered) = stripped(&serde_json::from_str(item)?, Some(known))
            {
                *item = if filtered.is_null() {
                    "".into()
                } else {
                    canonical_item(&filtered)?
                };
            }
        }
        self.items.retain(|item| !item.is_empty());
        Ok(())
    }

    pub(in super::super) fn prepare_bridge(&mut self, turn: &mut Turn, limit: usize) -> Result<()> {
        // HTTP has no upstream socket context. Include the previous input and
        // completed tool calls when a turn continues the conversation.
        let input = turn.input_items();
        let continuing =
            turn.previous_response_id.is_some() || input.iter().any(client_tools::is_output);
        // An explicit empty array survives a later turn with an omitted input.
        self.input_present = turn.input.is_some() || continuing && self.input_present;
        // An unbound first frame cannot resolve IDs from a previous client's
        // conversation. References to tool definitions in this input are local.
        if turn.previous_response_id.is_some()
            && self.items.is_empty()
            && !super::super::lite::local_references(input)
        {
            return Err(super::super::wire::missing_connection());
        }
        let current = input
            .iter()
            .map(canonical_item)
            .collect::<Result<Vec<_>>>()?;
        if !continuing || current.starts_with(&self.items) {
            self.items = current;
        } else {
            self.items.extend(current);
        }
        let bytes = self.items.iter().fold(2usize, |size, item| {
            size.saturating_add(item.len()).saturating_add(1)
        });
        if bytes > limit {
            return Err(super::invalid());
        }
        if continuing {
            turn.input = self.replayed_input()?;
            turn.previous_response_id = None;
        }
        Ok(())
    }

    pub(in super::super) fn prepare(
        &mut self,
        turn: &mut Turn,
        model: &str,
        tip: Option<&Anchor>,
        first: bool,
    ) -> Result<()> {
        let mut fields = turn.parameters(model);
        turn.add_event_fields(&mut fields);
        let parameters = signature(fields, turn.store.is_some())?;
        let previous = turn.previous_response_id.as_deref();
        self.input_present = turn.input.is_some() || previous.is_some() && self.input_present;
        if previous.is_none() {
            self.items.clear();
            self.has_tool_output = false;
        }

        let input = turn.input_items();
        self.has_tool_output |= input.iter().any(client_tools::is_output);
        // An anchored chain with a tool result always keeps the ID. The next
        // unanchored request starts its own history, so these bodies can be released.
        if self.has_tool_output {
            self.items.clear();
        } else {
            let delta = input
                .iter()
                .map(canonical_item)
                .collect::<Result<Vec<_>>>()?;
            // A client may send the complete prefix again instead of just its delta.
            let skip = if delta.starts_with(&self.items) {
                self.items.len()
            } else {
                0
            };
            self.items.extend(delta.into_iter().skip(skip));
        }

        let changed = self.parameters.replace(parameters) != Some(parameters);
        if !first
            && previous.is_some()
            && !self.has_tool_output
            && (changed || previous != tip.map(|anchor| anchor.id.as_str()))
        {
            turn.input = self.replayed_input()?;
            turn.previous_response_id = None;
        }
        Ok(())
    }

    fn replayed_input(&self) -> Result<Option<Value>> {
        if !self.input_present {
            return Ok(None);
        }
        let items = self
            .items
            .iter()
            .map(|item| serde_json::from_str(item))
            .collect::<serde_json::Result<_>>()?;
        Ok(Some(Value::Array(items)))
    }

    pub(super) fn observe(
        &mut self,
        seen: &mut HashSet<String>,
        kind: &str,
        event: &Value,
    ) -> Result<()> {
        if self.has_tool_output {
            return Ok(());
        }
        let output = match kind {
            "response.output_item.done" => std::slice::from_ref(&event["item"]),
            "response.completed" | "response.done" => event["response"]["output"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
            _ => return Ok(()),
        };
        for item in output {
            if !client_tools::is_call(item) {
                continue;
            }
            // Public event validation requires a call_id for these tool calls.
            let Some(id) = item["id"].as_str().or_else(|| item["call_id"].as_str()) else {
                continue;
            };
            if seen.insert(id.to_owned()) {
                self.items.push(canonical_item(item)?);
                self.input_present = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personal_keys::gateway::responses_ws::http::encrypted;
    use serde_json::json;

    #[test]
    fn bridge_preserves_absent_empty_and_explicit_null_inputs() {
        for (initial, expected) in [
            (None, None),
            (Some(json!([])), Some(json!([]))),
            (Some(Value::Null), Some(json!([null]))),
        ] {
            let mut replay = Replay::default();
            for (id, input) in [("resp_first", initial), ("resp_second", None)] {
                let mut frame =
                    json!({"type":"response.create","model":"demo","previous_response_id":id});
                if let Some(input) = input {
                    frame["input"] = input;
                }
                let mut turn = Turn::parse(&frame.to_string(), false).ok().unwrap();
                replay.prepare_bridge(&mut turn, 4096).ok().unwrap();
                let fields = turn.payload("demo");
                assert_eq!(fields.get("input"), expected.as_ref());
                assert!(!fields.contains_key("previous_response_id"));
            }
        }
    }

    #[test]
    fn bridge_removes_rejected_ciphertext_from_both_copies_of_a_replayed_prefix() {
        let history = json!([
            {"type":"compaction","encrypted_content":"fixture-old"},
            {"type":"reasoning","summary":[],"encrypted_content":"fixture-old"},
            {"role":"user","content":"first"}
        ]);
        let parse = |input: Value, previous: Option<&str>| {
            let body = json!({"type":"response.create","model":"demo","input":input,
                              "previous_response_id":previous});
            Turn::parse(&body.to_string(), false).ok().unwrap()
        };
        let mut replay = Replay::default();
        let mut first = parse(history.clone(), None);
        replay.prepare_bridge(&mut first, 4096).ok().unwrap();
        let known = encrypted::History::digests(&history);
        let mut next = history;
        next.as_array_mut()
            .unwrap()
            .push(json!({"type":"reasoning","encrypted_content":"fixture-new"}));
        let mut second = parse(next, Some("resp_first"));
        replay.strip_encrypted(&mut second, &known).ok().unwrap();
        replay.prepare_bridge(&mut second, 4096).ok().unwrap();
        assert_eq!(
            second.input.as_ref().unwrap(),
            &json!([
                {"type":"reasoning","summary":[]}, {"role":"user","content":"first"},
                {"type":"reasoning","encrypted_content":"fixture-new"}
            ])
        );
        let mut third = parse(
            json!([{"type":"compaction","encrypted_content":"fixture-old"}]),
            Some("resp_second"),
        );
        replay.strip_encrypted(&mut third, &known).ok().unwrap();
        replay.prepare_bridge(&mut third, 4096).ok().unwrap();
        assert_eq!(second.input, third.input);
    }
}
