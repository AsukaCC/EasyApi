//! xAI takes tool output as a string and its images in a following user message.
use super::{replay, text};
use serde_json::{Value, json};

fn url(value: &Value) -> Option<&str> {
    let raw = value
        .as_str()
        .or_else(|| {
            ["url", "image_url", "file_url"]
                .into_iter()
                .find_map(|key| {
                    let field = &value[key];
                    field
                        .as_str()
                        .or_else(|| field["url"].as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
        })?
        .trim();
    (!raw.is_empty() && !super::super::super::repair::empty_base64(raw)).then_some(raw)
}

fn listed(value: &Value) -> impl Iterator<Item = &str> {
    value["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(url)
}

fn image_part(v: &Value) -> bool {
    ["image", "image_url", "input_image"]
        .iter()
        .any(|kind| text(v, "type").eq_ignore_ascii_case(kind))
}

const NESTED: [&str; 3] = ["content", "output", "results"];
fn contains(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.iter().any(contains),
        Value::Object(_) if image_part(v) => url(v).is_some(),
        Value::Object(_) => {
            listed(v).next().is_some() || NESTED.iter().filter_map(|k| v.get(k)).any(contains)
        }
        _ => false,
    }
}

fn raw_key(item: &Value) -> Option<&'static str> {
    ["output", "content", "results"]
        .into_iter()
        .find(|k| !item[*k].is_null())
}

pub(super) fn attached(item: &Value) -> bool {
    replay::output(item)
        && (listed(item).next().is_some() || raw_key(item).is_some_and(|k| contains(&item[k])))
}

// Once at least one valid image is found, strip malformed siblings as upstream does.
fn strip(v: &mut Value, images: &mut Vec<String>) -> bool {
    if image_part(v) {
        images.extend(url(v).map(str::to_owned));
        return false;
    }
    match v {
        Value::Array(items) => {
            items.retain_mut(|item| strip(item, images));
            !items.is_empty()
        }
        Value::Object(obj) => {
            if obj.get("images").is_some_and(Value::is_array) {
                let entries = obj.remove("images").unwrap();
                images.extend(
                    entries
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(url)
                        .map(str::to_owned),
                );
            }
            for k in NESTED {
                if obj.get_mut(k).is_some_and(|value| !strip(value, images)) {
                    obj.remove(k);
                }
            }
            !obj.is_empty()
        }
        _ => !v.is_null(),
    }
}

fn remaining(v: &Value) -> String {
    if let Some(parts) = v.as_array()
        && parts.iter().all(|p| {
            ["text", "input_text", "output_text"]
                .iter()
                .any(|k| text(p, "type").eq_ignore_ascii_case(k))
        })
    {
        let lines = parts
            .iter()
            .map(|p| text(p, "text"))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if !lines.is_empty() {
            return lines.join("\n");
        }
        return "(empty)".into();
    }
    replay::string(v, "(empty)")
}

pub(super) fn prepare(item: &mut Value) {
    if !replay::output(item) {
        return;
    }
    // The shared custom-tool adapter stringifies null before replay can try content/results.
    if item.get("output").is_some_and(Value::is_null) {
        item.as_object_mut().unwrap().remove("output");
    }
    let mut images: Vec<_> = listed(item).map(str::to_string).collect();
    if let Some(k) = raw_key(item)
        && contains(&item[k])
    {
        let mut raw = item[k].take();
        item["output"] = if strip(&mut raw, &mut images) {
            remaining(&raw)
        } else {
            "(empty)".into()
        }
        .into();
    }
    if images.is_empty() {
        item.as_object_mut().unwrap().remove("images");
    } else {
        item["images"] = images.into();
    }
}

#[derive(Default)]
pub(super) struct Pending {
    content: Vec<Value>,
    last: String,
}

impl Pending {
    pub(super) fn append(&mut self, id: &str, item: &mut Value) {
        if let Some(Value::Array(images)) = item.as_object_mut().and_then(|o| o.remove("images")) {
            if self.last != id {
                self.content.push(json!({"type":"input_text","text":format!("[Tool output media for call {id}]")}));
                self.last = id.to_owned();
            }
            self.content.extend(
                images
                    .into_iter()
                    .map(|url| json!({"type":"input_image","image_url":url})),
            );
        }
    }

    pub(super) fn flush(&mut self, items: &mut Vec<Value>) {
        if !self.content.is_empty() {
            items.push(
                json!({"type":"message","role":"user","content":std::mem::take(&mut self.content)}),
            );
            self.last.clear();
        }
    }
}
