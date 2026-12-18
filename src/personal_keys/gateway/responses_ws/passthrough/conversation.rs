use super::audio::{self, BufferCommand};
use super::output::{Calls, OutputContent};
use super::{Map, Result, Value, invalid, paid};
use std::collections::HashSet;

pub(in super::super) enum ItemCommand {
    Create(usize),
    Buffer(BufferCommand),
    Retrieve(usize),
    Delete(usize),
}

enum Message {
    Client(Value),
    Buffered {
        id: Option<String>,
        digest: [u8; 32],
    },
    Output {
        id: String,
        content: OutputContent,
    },
}

// Some providers echo Responses image URLs in the nested chat representation.
fn same_content(expected: &Value, returned: &Value) -> bool {
    if expected == returned {
        return true;
    }
    let (Some(left), Some(right)) = (expected.as_array(), returned.as_array()) else {
        return false;
    };
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| {
            a == b
                || paid::conversation_image_part(a)
                    .zip(paid::conversation_image_part(b))
                    .is_some_and(|(original, echoed)| original == echoed)
        })
}

impl Message {
    fn id(&self) -> Option<&str> {
        match self {
            Self::Client(v) => v["id"].as_str(),
            Self::Output { id, .. } => Some(id),
            Self::Buffered { id, .. } => id.as_deref(),
        }
    }

    fn matches(&self, item: &Value) -> bool {
        match self {
            Self::Client(v) if v["type"] == "message" => {
                item["type"] == "message"
                    && item["role"] == "user"
                    && same_content(&v["content"], &item["content"])
            }
            Self::Client(v) => {
                item["type"] == v["type"]
                    && item["call_id"] == v["call_id"]
                    && same_content(&v["output"], &item["output"])
            }
            Self::Output { content, .. } => content.matches(item),
            Self::Buffered { id, digest } => id.is_some() && audio::matches_buffered(item, digest),
        }
    }
}

struct Item {
    message: Message,
    confirmed: bool,
    waiting: Option<ItemCommand>,
    sequence: u64,
    bytes: usize,
}

#[derive(Default)]
pub(in super::super) struct Conversation {
    items: Vec<Item>,
    buffer: audio::Buffer,
    // IDs stay reserved after deletion so late output events cannot revive them.
    used_ids: HashSet<String>,
    retired_count: usize,
    calls: Calls,
    cited_files: HashSet<String>,
    pub(in super::super) bytes: usize,
    pub(in super::super) sequence: u64,
    pub(in super::super) last_dispatch: u64,
}

impl Conversation {
    pub(in super::super) fn pending(&self) -> bool {
        self.buffer.pending_clears > 0
            || self.buffer.size(0) > 0
            || self
                .items
                .iter()
                .any(|i| !i.confirmed || i.waiting.is_some())
    }

    pub(in super::super) fn new_bytes(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.sequence > self.last_dispatch)
            .map(|i| i.bytes)
            .sum()
    }

    pub(in super::super) fn has_images(&self) -> bool {
        self.items.iter().any(|item| {
            let Message::Client(v) = &item.message else {
                return false;
            };
            let parts = if v["type"] == "message" {
                &v["content"]
            } else {
                &v["output"]
            };
            super::has_image_part(parts)
        })
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|i| i.message.id() == Some(id))
    }

    fn confirmed(&self, id: &str) -> Result<usize> {
        self.position(id)
            .filter(|&index| {
                let i = &self.items[index];
                i.confirmed && !matches!(i.waiting, Some(ItemCommand::Delete(_)))
            })
            .ok_or_else(invalid)
    }

    fn accepts_tool_result(&self, item: &Value) -> bool {
        if !paid::conversation_tool_result(item) {
            return false;
        }
        let Some(call) = self.calls.for_result(item) else {
            return false;
        };
        match call.item_id.as_deref() {
            Some(id) => self.confirmed(id).is_ok_and(|index| matches!(&self.items[index].message,
                Message::Output { content: OutputContent::Tool { call_id, .. }, .. } if Some(call_id.as_str()) == item["call_id"].as_str()
            )),
            None => true,
        }
    }

    // Personal keys may share an upstream account. A caller-provided ID is
    // not proof of access to a file in that account.
    fn may_reference_files(&self, item: &Value) -> bool {
        let parts = if item["type"] == "message" {
            &item["content"]
        } else {
            &item["output"]
        };
        parts.as_array().is_none_or(|parts| {
            parts.iter().all(|part| {
                part["file_id"]
                    .as_str()
                    .is_none_or(|id| self.cited_files.contains(id))
            })
        })
    }

    pub(in super::super) fn command(&self, body: &Map<String, Value>) -> Result<ItemCommand> {
        if body.get("event_id").is_some_and(|v| !v.is_string()) {
            return Err(invalid());
        }
        match body.get("type").and_then(Value::as_str) {
            Some(
                "input_audio_buffer.append"
                | "input_audio_buffer.clear"
                | "input_audio_buffer.commit",
            ) => self.buffer.command(body).map(ItemCommand::Buffer),
            Some("conversation.item.create") => {
                let item = body.get("item").ok_or_else(invalid)?;
                if !(paid::conversation_message(item) || self.accepts_tool_result(item))
                    || !self.may_reference_files(item)
                    || !body.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "type" | "event_id" | "item" | "previous_item_id"
                        )
                    })
                    || item["id"]
                        .as_str()
                        .is_some_and(|id| id == "root" || self.used_ids.contains(id))
                {
                    return Err(invalid());
                }
                let index = match body.get("previous_item_id") {
                    None | Some(Value::Null) => self.items.len(),
                    Some(Value::String(s)) if s == "root" => 0,
                    Some(Value::String(s)) => self.confirmed(s)? + 1,
                    _ => return Err(invalid()),
                };
                Ok(ItemCommand::Create(index))
            }
            Some(kind @ ("conversation.item.retrieve" | "conversation.item.delete")) => {
                if !body
                    .keys()
                    .all(|k| matches!(k.as_str(), "type" | "event_id" | "item_id"))
                {
                    return Err(invalid());
                }
                let index = self.confirmed(
                    body.get("item_id")
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?,
                )?;
                if self.items[index].waiting.is_some() {
                    return Err(invalid());
                }
                Ok(if kind == "conversation.item.retrieve" {
                    ItemCommand::Retrieve(index)
                } else {
                    ItemCommand::Delete(index)
                })
            }
            _ => Err(invalid()),
        }
    }

    pub(in super::super) fn fits(
        &self,
        bytes: usize,
        additional_entries: usize,
        limit: usize,
    ) -> bool {
        // Reserve space for provider-assigned IDs and for retired IDs that
        // keep delayed notifications from acting on a second item.
        self.bytes
            .saturating_add(self.buffer.size(0))
            .saturating_add(bytes)
            .saturating_add(
                (self.items.len()
                    + usize::from(self.buffer.size(0) > 0)
                    + self.retired_count
                    + self.calls.len()
                    + self.cited_files.len()
                    + additional_entries)
                    .saturating_mul(128),
            )
            <= limit
    }

    pub(in super::super) fn command_fits(
        &self,
        cmd: &ItemCommand,
        bytes: usize,
        limit: usize,
    ) -> bool {
        match cmd {
            ItemCommand::Create(_) => self.fits(bytes, 1, limit),
            ItemCommand::Buffer(BufferCommand::Append(chunk)) => {
                let previous = self.buffer.size(0);
                self.fits(
                    self.buffer.size(chunk.len()) - previous,
                    usize::from(previous == 0),
                    limit,
                )
            }
            _ => true,
        }
    }

    pub(in super::super) fn sent(&mut self, command: ItemCommand, item: Value, bytes: usize) {
        match command {
            ItemCommand::Create(index) => {
                self.sequence += 1;
                self.bytes += bytes;
                if let Some(id) = item["id"].as_str() {
                    self.used_ids.insert(id.to_owned());
                }
                self.items.insert(
                    index,
                    Item {
                        message: Message::Client(item),
                        confirmed: false,
                        waiting: None,
                        sequence: self.sequence,
                        bytes,
                    },
                );
            }
            ItemCommand::Buffer(BufferCommand::Append(chunk)) => self.buffer.append(&chunk),
            ItemCommand::Buffer(BufferCommand::Clear) => {
                self.buffer.take();
                self.buffer.pending_clears = self.buffer.pending_clears.saturating_add(1);
            }
            ItemCommand::Buffer(BufferCommand::Commit) => {
                let (digest, bytes) = self.buffer.take();
                self.bytes += bytes;
                self.sequence += 1;
                self.items.push(Item {
                    message: Message::Buffered { id: None, digest },
                    confirmed: false,
                    waiting: None,
                    sequence: self.sequence,
                    bytes,
                });
            }
            ItemCommand::Retrieve(index) | ItemCommand::Delete(index) => {
                self.items[index].waiting = Some(command)
            }
        }
    }

    // Only public events successfully delivered for this private response can
    // grant control of an output item. A standalone conversation notice cannot.
    pub(in super::super) fn observe_response(
        &mut self,
        event: &Value,
        receipt: &str,
        limit: usize,
    ) -> bool {
        match event["type"].as_str() {
            Some("response.output_text.annotation.added") => {
                self.remember_citation(&event["annotation"], limit)
            }
            Some("response.output_item.done") => {
                self.remember_output(&event["item"], receipt, limit)
            }
            Some("response.completed" | "response.done")
                if event["response"]["status"].is_null()
                    || event["response"]["status"] == "completed" =>
            {
                event["response"]["output"].as_array().is_none_or(|items| {
                    items
                        .iter()
                        .all(|item| self.remember_output(item, receipt, limit))
                })
            }
            _ => true,
        }
    }

    // Only structured file annotations in a provider's delivered assistant
    // output grant a reference. Text, tool arguments and client echoes do not.
    fn remember_citation(&mut self, citation: &Value, limit: usize) -> bool {
        if !matches!(
            citation["type"].as_str(),
            Some("file_citation" | "file_path")
        ) {
            return true;
        }
        let Some(id) = citation["file_id"].as_str().filter(|id| paid::valid_id(id)) else {
            return true;
        };
        if self.cited_files.contains(id) {
            return true;
        }
        if !self.fits(0, 1, limit) {
            return false;
        }
        self.cited_files.insert(id.to_owned());
        true
    }

    // Only called with an item belonging to a validated response on this socket.
    // The generation meters output at its terminal event. Input reservations
    // only include client-staged bytes.
    fn remember_output(&mut self, item: &Value, receipt: &str, limit: usize) -> bool {
        if item["type"] == "message"
            && item["role"] == "assistant"
            && let Some(parts) = item["content"].as_array()
        {
            let mut annotations = parts
                .iter()
                .filter(|p| p["type"] == "output_text" && p["text"].is_string())
                .filter_map(|p| p["annotations"].as_array())
                .flatten();
            if !annotations.all(|a| self.remember_citation(a, limit)) {
                return false;
            }
        }
        let id = match item.get("id") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if id != "root" && paid::valid_id(id) => Some(id.as_str()),
            _ => return true,
        };
        let new_item = id.is_some_and(|id| !self.used_ids.contains(id));
        if !new_item
            && !matches!(
                item["type"].as_str(),
                Some("function_call" | "custom_tool_call")
            )
        {
            return true;
        }
        let Some(content) = OutputContent::read(item) else {
            return true;
        };
        let new_call = matches!(&content, OutputContent::Tool { call_id, .. } if !self.calls.contains(call_id));
        let additional_entries = usize::from(new_item) + usize::from(new_call);
        if !self.fits(0, additional_entries, limit) {
            return false;
        }
        self.calls.observe(receipt, &content, id);
        let Some(id) = id.filter(|_| new_item) else {
            return true;
        };
        self.used_ids.insert(id.to_owned());
        self.items.push(Item {
            message: Message::Output {
                id: id.to_owned(),
                content,
            },
            confirmed: true,
            waiting: None,
            sequence: 0,
            bytes: 0,
        });
        true
    }

    pub(in super::super) fn acknowledge(&mut self, event: &Value) -> bool {
        let item = &event["item"];
        match event["type"].as_str() {
            Some("input_audio_buffer.cleared") => {
                if self.buffer.pending_clears == 0 {
                    return false;
                }
                self.buffer.pending_clears -= 1;
                true
            }
            Some("input_audio_buffer.committed") => {
                let Some(id) = event["item_id"]
                    .as_str()
                    .filter(|s| paid::valid_id(s) && *s != "root")
                else {
                    return false;
                };
                if self.used_ids.contains(id) {
                    return false;
                }
                let Some(item) = self
                    .items
                    .iter_mut()
                    .find(|i| matches!(i.message, Message::Buffered { id: None, .. }))
                else {
                    return false;
                };
                if let Message::Buffered { id: assigned, .. } = &mut item.message {
                    *assigned = Some(id.to_owned());
                }
                self.used_ids.insert(id.to_owned());
                item.confirmed = true;
                true
            }
            Some(
                "conversation.item.created" | "conversation.item.added" | "conversation.item.done",
            ) => {
                let Some(id) = item["id"]
                    .as_str()
                    .filter(|s| paid::valid_id(s) && *s != "root")
                else {
                    return true;
                };
                let existing = self.position(id);
                if existing.is_none() && self.used_ids.contains(id) {
                    return false;
                }
                let index = existing.or_else(|| {
                    let mut matches = self
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(_, i)| i.message.id().is_none() && i.message.matches(item));
                    let (index, _) = matches.next()?;
                    matches.next().is_none().then_some(index)
                });
                if let Some(index) = index {
                    let entry = &mut self.items[index];
                    if !matches!(entry.message, Message::Output { .. })
                        && !entry.message.matches(item)
                    {
                        return false;
                    }
                    if !entry.confirmed
                        && let Message::Client(v) = &mut entry.message
                    {
                        v["id"] = Value::String(id.to_owned());
                        self.used_ids.insert(id.to_owned());
                        entry.confirmed = true;
                    }
                }
                true
            }
            Some(
                kind @ ("conversation.item.input_audio_transcription.delta"
                | "conversation.item.input_audio_transcription.completed"
                | "conversation.item.input_audio_transcription.failed"),
            ) => {
                let Some(index) = event["item_id"]
                    .as_str()
                    .and_then(|id| self.confirmed(id).ok())
                else {
                    return false;
                };
                let Some(part) = event["content_index"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                else {
                    return false;
                };
                let is_audio = match &self.items[index].message {
                    Message::Client(message) => {
                        message["role"] == "user"
                            && message["content"]
                                .get(part)
                                .is_some_and(|p| p["type"] == "input_audio")
                    }
                    Message::Buffered { .. } => part == 0,
                    Message::Output { .. } => false,
                };
                is_audio
                    && match kind {
                        "conversation.item.input_audio_transcription.delta" => {
                            event["delta"].is_string()
                        }
                        "conversation.item.input_audio_transcription.completed" => {
                            event["transcript"].is_string()
                        }
                        _ => event["error"].is_object(),
                    }
            }
            Some("conversation.item.retrieved") => {
                let Some(i) = item["id"]
                    .as_str()
                    .and_then(|s| self.position(s))
                    .map(|n| &mut self.items[n])
                else {
                    return false;
                };
                if !matches!(i.waiting, Some(ItemCommand::Retrieve(_))) || !i.message.matches(item)
                {
                    return false;
                }
                i.waiting = None;
                true
            }
            Some("conversation.item.deleted") => {
                let Some(id) = event["item_id"].as_str() else {
                    return false;
                };
                let Some(index) = self.position(id) else {
                    return false;
                };
                if !matches!(self.items[index].waiting, Some(ItemCommand::Delete(_))) {
                    return false;
                }
                self.bytes -= self.items.remove(index).bytes;
                self.retired_count += 1;
                true
            }
            _ => true,
        }
    }

    pub(in super::super) fn with_input(
        &self,
        body: &Map<String, Value>,
        project: fn(&Value) -> Value,
    ) -> Option<Map<String, Value>> {
        if self.bytes == 0 {
            return None;
        }
        let mut result = body.clone();
        let mut input: Vec<_> = self
            .items
            .iter()
            .filter_map(|i| match &i.message {
                Message::Client(v) => Some(project(v)),
                Message::Buffered {digest,..} => Some(project(&serde_json::json!({
                    "type":"message","role":"user","content":[{"type":"input_audio","sha256":hex::encode(digest)}]
                }))),
                Message::Output { .. } => None,
            })
            .collect();
        match result.remove("input") {
            Some(Value::Array(mut items)) => input.append(&mut items),
            Some(Value::Null) | None => (),
            Some(v) => input.push(v),
        }
        result.insert("input".into(), Value::Array(input));
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn buffer_commit_tracks_only_written_audio_and_requires_its_own_acknowledgement() {
        let mut c = Conversation::default();
        let append = json!({"type":"input_audio_buffer.append","audio":"AQI="});
        let commit = json!({"type":"input_audio_buffer.commit"});
        let ack = json!({"type":"input_audio_buffer.committed","item_id":"buf"});
        let lookup = json!({"type":"conversation.item.retrieve","item_id":"buf"});
        assert!(!c.acknowledge(&ack));
        assert!(c.command(commit.as_object().unwrap()).is_err());
        let append = c.command(append.as_object().unwrap()).ok().unwrap();
        assert!(!c.command_fits(&append, 0, 131));
        assert!(c.command_fits(&append, 0, 132));
        c.sent(append, Value::Null, 0);
        assert!(c.with_input(&Map::new(), Value::clone).is_none());
        let command = c.command(commit.as_object().unwrap()).ok().unwrap();
        c.sent(command, Value::Null, 0);
        assert_eq!(c.new_bytes(), 4);
        assert!(c.command(lookup.as_object().unwrap()).is_err());
        assert!(c.acknowledge(&ack));
        assert!(!c.acknowledge(&ack));
        let command = c.command(lookup.as_object().unwrap()).ok().unwrap();
        c.sent(command, Value::Null, 0);
        let mut read = json!({"type":"conversation.item.retrieved","item":{"type":"message","role":"user","id":"buf","content":[{"type":"input_audio","audio":"Aw=="}]}});
        assert!(!c.acknowledge(&read));
        read["item"]["content"][0]["audio"] = "AQI=".into();
        assert!(c.acknowledge(&read));
        let delete = json!({"type":"conversation.item.delete","item_id":"buf"});
        let command = c.command(delete.as_object().unwrap()).ok().unwrap();
        c.sent(command, Value::Null, 0);
        assert!(c.acknowledge(&json!({"type":"conversation.item.deleted","item_id":"buf"})));
        assert_eq!(c.new_bytes(), 0);
        assert!(!c.acknowledge(&ack));
    }

    #[test]
    fn only_matching_generated_content_is_retrievable_and_deletion_survives_terminal_replay() {
        let mut c = Conversation::default();
        let item = json!({"id":"msg_a","type":"message","role":"assistant","content":[{"type":"output_text","text":"yes"}]});
        let retrieve = json!({"type":"conversation.item.retrieve","item_id":"msg_a"});
        let delete = json!({"type":"conversation.item.delete","item_id":"msg_a"});
        assert!(c.remember_output(&item, "resp_test", 128));
        assert!(c.with_input(&Map::new(), Value::clone).is_none());
        assert_eq!((c.bytes, c.new_bytes()), (0, 0));
        let command = c.command(retrieve.as_object().unwrap()).ok().unwrap();
        c.sent(command, Value::Null, 100);
        let mut changed = item.clone();
        changed["content"][0]["text"] = json!("different");
        assert!(!c.acknowledge(&json!({"type":"conversation.item.retrieved","item":changed})));
        assert!(c.pending());
        assert!(c.acknowledge(&json!({"type":"conversation.item.retrieved","item":item})));
        let command = c.command(delete.as_object().unwrap()).ok().unwrap();
        c.sent(command, Value::Null, 100);
        assert!(c.acknowledge(&json!({"type":"conversation.item.deleted","item_id":"msg_a"})));
        assert!(c.remember_output(&item, "resp_test", 128));
        assert!(c.command(retrieve.as_object().unwrap()).is_err());
        let mut second = item;
        second["id"] = json!("msg_b");
        assert!(!c.remember_output(&second, "resp_test", 128));
    }

    #[test]
    fn tool_outputs_bind_to_the_observed_call_and_keep_their_wire_shape() {
        let mut c = Conversation::default();
        let mut call =
            json!({"type":"custom_tool_call","name":"clock","call_id":"call_1","input":"now"});
        let result = json!({"type":"custom_tool_call_output","call_id":"call_1","output":[{"type":"input_text","text":"noon"}]});
        let create = json!({"type":"conversation.item.create","item":result});
        let fields = create.as_object().unwrap();
        assert!(c.command(fields).is_err());
        assert!(c.remember_output(&call, "resp_1", 4096));
        let mut wrong = create.clone();
        wrong["item"]["type"] = "function_call_output".into();
        assert!(c.command(wrong.as_object().unwrap()).is_err());
        let command = c.command(fields).ok().unwrap();
        c.sent(command, result.clone(), 128);
        let mut confirmed = result.clone();
        confirmed["id"] = "out_1".into();
        assert!(c.acknowledge(&json!({"type":"conversation.item.created","item":confirmed})));
        assert_eq!(
            c.with_input(&Map::new(), Value::clone).unwrap()["input"][0],
            confirmed
        );
        let audit = c.with_input(&Map::new(), super::super::audit_item).unwrap();
        assert_eq!(audit["input"][0]["content"], result["output"]);
        call["id"] = "item_1".into();
        assert!(c.remember_output(&call, "resp_1", 4096));
        assert!(c.command(fields).is_ok());
        let delete = json!({"type":"conversation.item.delete","item_id":"item_1"});
        let command = c.command(delete.as_object().unwrap()).ok().unwrap();
        c.sent(command, Value::Null, 0);
        assert!(c.command(fields).is_err());
        assert!(c.acknowledge(&json!({"type":"conversation.item.deleted","item_id":"item_1"})));
        call.as_object_mut().unwrap().remove("id");
        assert!(c.remember_output(&call, "resp_1", 4096));
        assert!(c.command(fields).is_err());

        let mut other = Conversation::default();
        assert!(other.remember_output(&call, "resp_2", 4096));
        assert!(other.remember_output(&call, "resp_3", 4096));
        assert!(other.command(fields).is_err());
    }

    #[test]
    fn staged_picture_is_available_until_its_deletion_is_confirmed() {
        let mut c = Conversation::default();
        let picture = json!({"type":"image_url","image_url":{"url":"https://example.invalid/p.png","detail":"low"}});
        let mut create = json!({"type":"conversation.item.create","item":{"type":"message","role":"user","id":"pic","content":[picture]}});
        let turn = paid::Turn::parse(r#"{"type":"response.create","model":"gpt-4.1-mini"}"#, true)
            .ok()
            .unwrap();
        let cmd = c.command(create.as_object().unwrap()).ok().unwrap();
        c.sent(cmd, create["item"].clone(), 256);
        let mut echoed = create["item"].clone();
        echoed["content"][0] = json!({"type":"input_image","image_url":"https://example.invalid/p.png","detail":"low"});
        assert!(c.acknowledge(&json!({"type":"conversation.item.created","item":echoed})));
        assert!(!c.pending());
        let mut wrong = echoed.clone();
        wrong["content"][0]["detail"] = "high".into();
        assert!(!same_content(&create["item"]["content"], &wrong["content"]));
        assert_eq!(turn.context(None, &c).ok(), Some((256, true)));
        let cmd = c
            .command(
                json!({"type":"conversation.item.delete","item_id":"pic"})
                    .as_object()
                    .unwrap(),
            )
            .ok()
            .unwrap();
        c.sent(cmd, Value::Null, 0);
        assert!(c.has_images());
        assert!(c.acknowledge(&json!({"type":"conversation.item.deleted","item_id":"pic"})));
        assert_eq!(turn.context(None, &c).ok(), Some((0, false)));
        create["item"]["id"] = "file_item".into();
        create["item"]["content"] = json!([{"type":"input_image","file_id":"file_fixture"}]);
        assert!(c.command(create.as_object().unwrap()).is_err());
        let citation = json!({"type":"response.output_item.done","item":{"type":"message","role":"assistant",
            "content":[{"type":"output_text","text":"picture","annotations":[{"type":"file_citation","file_id":"file_fixture"}]}]}});
        assert!(c.observe_response(&citation, "turn", 4096));
        assert!(
            Conversation::default()
                .command(create.as_object().unwrap())
                .is_err()
        );
        let cmd = c.command(create.as_object().unwrap()).ok().unwrap();
        c.sent(cmd, create["item"].clone(), 128);
        let mut echo = create["item"].clone();
        echo["content"][0]["file_id"] = "file_different".into();
        assert!(!c.acknowledge(&json!({"type":"conversation.item.added","item":echo})));
        assert!(c.pending());
        echo["content"][0] =
            json!({"type":"input_image","file_id":"file_fixture","image_url":null,"detail":"auto"});
        assert!(c.acknowledge(&json!({"type":"conversation.item.done","item":echo})));
        assert!(!c.pending());
        assert_eq!(turn.context(None, &c).ok(), Some((128, true)));
        create["item"]["id"] = "pic2".into();
        for invalid in [
            json!({"type":"input_image","image_url":"data:image/png;base64,"}),
            json!({"type":"input_image","file_id":""}),
            json!({"type":"input_image","file_id":"file_fixture","image_url":"https://example.invalid/p.png"}),
            json!({"type":"input_audio","data":"fixture"}),
            json!({"type":"input_image","image_url":{"url":"https://example.invalid/p.png","data":"extra"}}),
        ] {
            create["item"]["content"] = json!([invalid]);
            assert!(c.command(create.as_object().unwrap()).is_err());
        }
    }

    #[test]
    fn deletion_preserves_bytes_of_newer_insertions_and_their_audit_order() {
        fn send(c: &mut Conversation, body: Value, bytes: usize) {
            let cmd = c
                .command(body.as_object().unwrap())
                .unwrap_or_else(|_| panic!("fixture command rejected"));
            c.sent(cmd, body["item"].clone(), bytes);
        }
        let mut c = Conversation::default();
        for (id, after, bytes) in [
            ("first", Value::Null, 70),
            ("last", json!("first"), 10),
            ("middle", json!("first"), 12),
            ("head", json!("root"), 8),
        ] {
            let item = json!({"type":"message","role":"user","id":id,"content":id});
            send(
                &mut c,
                json!({"type":"conversation.item.create","item":item,"previous_item_id":after}),
                bytes,
            );
            assert!(c.acknowledge(&json!({"type":"conversation.item.created","item":item})));
            if id == "first" {
                c.last_dispatch = c.sequence;
            }
        }
        let delete = json!({"type":"conversation.item.delete","item_id":"first"});
        send(&mut c, delete.clone(), 0);
        let deleted = json!({"type":"conversation.item.deleted","item_id":"first"});
        assert!(c.acknowledge(&deleted));
        assert!(!c.acknowledge(&deleted));
        assert!(c.command(delete.as_object().unwrap()).is_err());
        assert_eq!(c.new_bytes(), 30);
        let audit = c.with_input(&Map::new(), Value::clone).unwrap();
        let order: Vec<_> = audit["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap())
            .collect();
        assert_eq!(order, ["head", "middle", "last"]);
    }
}
