//! The Grok text endpoint adds native search to token cost, at a per-thousand price.
use super::{Error, Result};
use crate::groups::{point_number, point_units};
use bigdecimal::BigDecimal;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub(super) fn declaration(tool: &Value) -> bool {
    matches!(tool["type"].as_str(), Some("web_search" | "x_search"))
}

pub(super) fn messages_tool(tool: &Value) -> bool {
    tool["type"]
        .as_str()
        .is_some_and(|kind| kind.starts_with("web_search"))
}

fn search_name(tool: &Value) -> bool {
    tool["name"].as_str().is_some_and(|name| {
        ["tool_search", "web_search", "x_search"]
            .iter()
            .any(|s| name.trim().eq_ignore_ascii_case(s))
    })
}

pub(super) fn messages_declared(body: &serde_json::Map<String, Value>) -> bool {
    body.get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| {
            tools
                .iter()
                .any(|tool| messages_tool(tool) || search_name(tool))
        })
}

pub(super) fn declared(body: &serde_json::Map<String, Value>) -> bool {
    let top = body
        .get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let additional = body
        .get("input")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item["type"] == "additional_tools")
        .flat_map(|item| item["tools"].as_array().into_iter().flatten());
    top.chain(additional).any(|tool| {
        declaration(tool)
            || tool["type"] == "tool_search"
            || matches!(tool["type"].as_str(), Some("function" | "custom")) && search_name(tool)
            || tool["type"] == "namespace"
                && ["tools", "children"]
                    .iter()
                    .filter_map(|k| tool[k].as_array())
                    .flatten()
                    .any(|child| child["type"] == "function" && search_name(child))
    })
}

pub(super) fn price(config: Option<&str>) -> Result<String> {
    let config: Value = serde_json::from_str(config.unwrap_or("{}"))?;
    match &config["search_price_per_1k"] {
        Value::Null => Ok("5".into()),
        Value::Number(n) => {
            let units = point_units(n.as_str(), 8).map_err(|_| Error::storage())?;
            Ok(point_number(units.max(0), 8).to_string())
        }
        _ => Err(Error::storage()),
    }
}

pub(super) fn surcharge(price: Option<&str>, count: i64) -> Result<BigDecimal> {
    if count == 0 {
        return Ok(BigDecimal::default());
    }
    let units = price
        .and_then(|s| point_units(s, 8).ok())
        .filter(|n| *n >= 0 && count > 0)
        .ok_or_else(Error::storage)?;
    Ok(BigDecimal::new(units.into(), 11) * count)
}

#[derive(Default)]
pub(super) struct Calls {
    count: i64,
    finished: bool,
    ids: HashSet<[u8; 32]>,
    // Ordinals distinguish separate id-less calls, while matching the same calls in the terminal array.
    anonymous: HashMap<[u8; 32], i64>,
}

impl Calls {
    pub fn count(&self) -> i64 {
        self.count
    }

    pub fn observe(&mut self, event: &Value, stream: bool) {
        self.observe_mapped(event, stream, |_| None);
    }

    pub fn observe_mapped(
        &mut self,
        event: &Value,
        stream: bool,
        project: impl Fn(&Value) -> Option<Value>,
    ) {
        if self.finished {
            return;
        }
        let kind = event["type"].as_str().unwrap_or_default().trim();
        let done = kind == "response.output_item.done";
        self.finished = !stream
            || matches!(
                kind,
                "response.completed"
                    | "response.done"
                    | "response.failed"
                    | "response.incomplete"
                    | "response.cancelled"
                    | "response.canceled"
            );
        if stream && !done && !matches!(kind, "response.completed" | "response.done") {
            return;
        }
        // A non-streamed JSON response prefers the nested array. SSE envelopes
        // may report completions in item, response.output or a top-level output.
        let nested = event["response"]["output"].as_array();
        let top = event["output"]
            .as_array()
            .filter(|_| stream || nested.is_none());
        let items = event
            .get("item")
            .filter(|_| stream)
            .into_iter()
            .chain(nested.into_iter().flatten())
            .chain(top.into_iter().flatten());
        let mut ordinals = HashMap::new();
        for item in items {
            let mapped = project(item);
            let item = mapped.as_ref().unwrap_or(item);
            if !crate::accounts::grok_quota::native_search_call(item) {
                continue;
            }
            if !stream {
                self.count += 1;
                continue;
            }
            let id = [
                &item["call_id"],
                &item["id"],
                &item["item"]["call_id"],
                &item["item"]["id"],
            ]
            .into_iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .find(|s| !s.is_empty());
            if let Some(id) = id {
                if self.ids.insert(Sha256::digest(id.as_bytes()).into()) {
                    self.count += 1;
                }
            } else {
                let mut hash = Sha256::new();
                for name in ["type", "name"] {
                    let value = item[name]
                        .as_str()
                        .unwrap_or_default()
                        .trim()
                        .to_lowercase();
                    hash.update(value.len().to_be_bytes());
                    hash.update(value);
                }
                let key: [u8; 32] = hash.finalize().into();
                let seen = self.anonymous.entry(key).or_default();
                if done {
                    *seen += 1;
                    self.count += 1;
                } else {
                    let ordinal = ordinals.entry(key).or_insert(0);
                    *ordinal += 1;
                    if *ordinal > *seen {
                        *seen = *ordinal;
                        self.count += 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn item_ordinals_survive_terminal_repetition() {
        let mut calls = Calls::default();
        let item = json!({"type":"x_search_call"});
        let with_id =
            json!({"type":"function_call","name":"web_search","item":{"id":"fixture-call"}});
        for i in [&item, &item, &with_id, &with_id] {
            calls.observe(&json!({"type":"response.output_item.done","item":i}), true);
        }
        let complete =
            json!({"type":"response.completed","response":{"output":[item,with_id,item,item]}});
        calls.observe(&complete, true);
        calls.observe(&complete, true);
        assert_eq!(calls.count(), 4);
        let mut json_calls = Calls::default();
        json_calls.observe(
            &json!({"output":[item],"response":{"output":[item,item]}}),
            false,
        );
        assert_eq!(json_calls.count(), 2);
    }
}
