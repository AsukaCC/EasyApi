use super::{Value, paid};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, hash_map::Entry};

pub(super) enum OutputContent {
    Assistant {
        text: [u8; 32],
        details: Option<[u8; 32]>,
    },
    Tool {
        digest: [u8; 32],
        call_id: String,
        result_type: &'static str,
    },
}

pub(super) struct Call {
    receipt: String,
    signature: [u8; 32],
    pub(super) item_id: Option<String>,
    result_type: &'static str,
}

#[derive(Default)]
pub(super) struct Calls(HashMap<String, Option<Call>>);

impl Calls {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    pub(super) fn for_result(&self, result: &Value) -> Option<&Call> {
        let call = self.0.get(result["call_id"].as_str()?)?.as_ref()?;
        (result["type"] == call.result_type).then_some(call)
    }

    // Some Responses providers supply only call_id until the terminal snapshot.
    // Associate the optional item ID only when both observations agree.
    pub(super) fn observe(&mut self, receipt: &str, content: &OutputContent, id: Option<&str>) {
        let OutputContent::Tool {
            digest,
            call_id,
            result_type,
        } = content
        else {
            return;
        };
        match self.0.entry(call_id.clone()) {
            Entry::Vacant(slot) => {
                slot.insert(Some(Call {
                    receipt: receipt.to_owned(),
                    signature: *digest,
                    item_id: id.map(str::to_owned),
                    result_type,
                }));
            }
            Entry::Occupied(mut slot) => {
                if let Some(call) = slot.get_mut() {
                    if call.receipt != receipt
                        || call.signature != *digest
                        || call.item_id.as_deref().zip(id).is_some_and(|(a, b)| a != b)
                    {
                        slot.insert(None);
                    } else if call.item_id.is_none() {
                        call.item_id = id.map(str::to_owned);
                    }
                }
            }
        }
    }
}

fn digest(mut value: Value) -> Option<[u8; 32]> {
    value.sort_all_objects();
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, &value).ok()?;
    Some(digest.finalize().into())
}

impl OutputContent {
    pub(super) fn matches(&self, item: &Value) -> bool {
        match (self, Self::read(item)) {
            (
                Self::Assistant { text, details },
                Some(Self::Assistant {
                    text: seen,
                    details: returned,
                }),
            ) => *text == seen && (returned.is_none() || *details == returned),
            (
                Self::Tool {
                    digest: expected, ..
                },
                Some(Self::Tool { digest: seen, .. }),
            ) => *expected == seen,
            _ => false,
        }
    }

    pub(super) fn read(item: &Value) -> Option<Self> {
        let (argument_field, result_type) = match item["type"].as_str()? {
            "message" => return Self::assistant(item),
            "function_call" => ("arguments", "function_call_output"),
            "custom_tool_call" => ("input", "custom_tool_call_output"),
            _ => return None,
        };
        let call_id = item["call_id"].as_str().filter(|s| paid::valid_id(s))?;
        if item["name"].as_str()?.is_empty() || !item[argument_field].is_string() {
            return None;
        }
        // Status and object describe the event envelope. The item ID, call ID,
        // namespace, tool name and its exact input remain bound to this socket.
        let mut fields = item.as_object()?.clone();
        fields.remove("id"); // The enclosing conversation independently checks the item ID.
        fields.remove("status");
        fields.remove("object");
        Some(Self::Tool {
            digest: digest(Value::Object(fields))?,
            call_id: call_id.to_owned(),
            result_type,
        })
    }

    // A Realtime lookup can omit optional details and shorten the part type.
    // Match each text, refusal or audio transcript and any returned details.
    fn assistant(item: &Value) -> Option<Self> {
        if item["type"] != "message" || item["role"] != "assistant" {
            return None;
        }
        let parts = item["content"].as_array().filter(|p| !p.is_empty())?;
        let mut text = Sha256::new();
        let mut has_details = false;
        for part in parts {
            let (kind, field) = match part["type"].as_str()? {
                "output_text" | "text" => (0, "text"),
                "refusal" => (1, "refusal"),
                "output_audio" | "audio" => (2, "transcript"),
                _ => return None,
            };
            let value = part[field].as_str()?;
            text.update([kind]);
            text.update((value.len() as u64).to_be_bytes());
            text.update(value.as_bytes());
            has_details |= part.as_object()?.len() > 2;
        }
        let details = if has_details {
            let mut canonical = item["content"].clone();
            for part in canonical.as_array_mut()? {
                match part["type"].as_str() {
                    Some("text") => part["type"] = "output_text".into(),
                    Some("audio") => part["type"] = "output_audio".into(),
                    _ => (),
                }
            }
            Some(digest(canonical)?)
        } else {
            None
        };
        Some(Self::Assistant {
            text: text.finalize().into(),
            details,
        })
    }
}
