use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub(super) use crate::image_request::output::normalize_image;

fn compact(item: &Value) -> bool {
    matches!(
        item["type"].as_str().map(str::trim),
        Some("compaction" | "compaction_summary")
    )
}

// The native Responses path subscribes to text, summary, tool-added and argument deltas.
#[derive(Default)]
pub(in super::super) struct Deltas {
    text: String,
    reasoning: String,
    calls: Vec<(Value, String)>,
    indices: HashMap<i64, usize>,
}

impl Deltas {
    pub(in super::super) fn add(&mut self, event: &Value) {
        let delta = event["delta"].as_str().unwrap_or_default();
        let index = event["output_index"].as_i64().unwrap_or_default();
        match event["type"].as_str() {
            Some("response.output_text.delta") => self.text.push_str(delta),
            Some("response.reasoning_summary_text.delta") => self.reasoning.push_str(delta),
            Some("response.output_item.added") => {
                let item = &event["item"];
                if !matches!(
                    item["type"].as_str(),
                    Some("function_call" | "custom_tool_call")
                ) {
                    return;
                }
                let mut call = json!({"type":"function_call"});
                for key in ["call_id", "name", "namespace", "encrypted_content"] {
                    if let Some(v) = item[key].as_str().filter(|s| !s.is_empty()) {
                        call[key] = v.into();
                    }
                }
                if let Some(sealed) = item.get("encrypted_function_args") {
                    call["encrypted_function_args"] = sealed.clone();
                }
                self.indices.insert(index, self.calls.len());
                self.calls.push((call, String::new()));
            }
            Some("response.function_call_arguments.delta") => {
                if let Some(i) = self.indices.get(&index) {
                    self.calls[*i].1.push_str(delta);
                }
            }
            _ => (),
        }
    }
    pub(in super::super) fn finish(self) -> Vec<Value> {
        let mut out = Vec::new();
        if !self.reasoning.is_empty() {
            out.push(json!({"type":"reasoning","summary":[{"type":"summary_text","text":self.reasoning}]}));
        }
        if !self.text.is_empty() {
            out.push(json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":self.text}]}));
        }
        for (mut call, args) in self.calls {
            if !args.is_empty() {
                call["arguments"] = args.into();
            }
            out.push(call);
        }
        out
    }
}

#[derive(Default)]
pub(super) struct Output {
    done: Vec<Value>,
    added_compact: Vec<Value>,
    deltas: Deltas,
}

impl Output {
    pub(super) fn add(&mut self, mut event: Value) {
        let kind = event["type"].as_str();
        if kind == Some("response.output_item.done") && event["item"].is_object() {
            let mut item = event["item"].take();
            normalize_image(&mut item);
            self.done.push(item);
        } else if kind == Some("response.output_item.added") && compact(&event["item"]) {
            self.added_compact.push(event["item"].take());
        } else if self.done.is_empty() && self.added_compact.is_empty() {
            self.deltas.add(&event);
        }
    }
    pub(super) fn finish(mut self) -> Vec<Value> {
        if !self.done.iter().any(compact) {
            self.done.append(&mut self.added_compact);
        }
        if self.done.is_empty() {
            return self.deltas.finish();
        }
        let mut seen = HashSet::new();
        self.done.retain(|item| {
            let id = item["id"].as_str().map(str::trim).filter(|s| !s.is_empty());
            seen.insert(id.map_or_else(|| item.to_string(), str::to_owned))
        });
        self.done
    }
}

pub(super) fn fix_arguments(item: &mut Value) {
    if !matches!(
        item["type"].as_str(),
        Some("function_call" | "custom_tool_call")
    ) {
        return;
    }
    let Some(args) = item["arguments"].as_str() else {
        return;
    };
    if args.is_empty() || !args.len().is_multiple_of(2) {
        return;
    }
    let Some((left, right)) = args.split_at_checked(args.len() / 2) else {
        return;
    };
    if left == right
        && left.trim_start().starts_with(['{', '['])
        && serde_json::from_str::<serde::de::IgnoredAny>(left).is_ok()
    {
        item["arguments"] = left.to_owned().into();
    }
}
