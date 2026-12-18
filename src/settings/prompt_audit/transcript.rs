//! Fixed-version prompt guard transcript selection. The first region is scanned
//! separately so older history cannot displace the most recent user input.
use crate::settings::risk_control::Body;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::HashSet;

pub(super) const PRIORITY: &str = "\0SUB2API_PROMPT_AUDIT_PRIORITY_END\0";

#[derive(Clone, Copy, PartialEq)]
enum Role {
    User,
    Assistant,
    Other,
}
fn role(s: &str) -> Option<Role> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "user" => Some(Role::User),
        "assistant" | "model" => Some(Role::Assistant),
        "tool" | "system" | "developer" => Some(Role::Other),
        _ => None,
    }
}
fn add<'a>(out: &mut Vec<(Role, &'a str)>, role: Role, text: Option<&'a str>) {
    if let Some(s) = text.map(str::trim).filter(|s| !s.is_empty()) {
        out.push((role, s));
    }
}
fn content<'a>(out: &mut Vec<(Role, &'a str)>, r: Role, v: &'a Value) {
    match v {
        Value::Array(items) => {
            for v in items {
                let kind = v["type"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                if matches!(kind.as_str(), "" | "text" | "input_text" | "output_text") {
                    add(out, r, v["text"].as_str());
                } else if kind == "input_audio" && r == Role::User {
                    add(out, r, v["transcript"].as_str());
                }
            }
        }
        Value::Object(_) => add(out, r, v["text"].as_str()),
        _ => add(out, r, v.as_str()),
    }
}
fn responses<'a>(out: &mut Vec<(Role, &'a str)>, input: &'a Value) {
    match input {
        Value::String(s) => add(out, Role::User, Some(s)),
        Value::Array(items) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    add(out, Role::User, Some(s));
                } else if let Some(r) = role(item["role"].as_str().unwrap_or("")) {
                    if let Some(v) = item.get("content") {
                        content(out, r, v);
                    } else {
                        add(out, r, item["text"].as_str());
                    }
                }
            }
        }
        Value::Object(_) => {
            if let Some(r) = role(input["role"].as_str().unwrap_or("")) {
                content(out, r, &input["content"]);
            }
        }
        _ => (),
    }
}
fn media_payload(s: &str) -> bool {
    let trimmed = s.trim();
    let prefix = trimmed.as_bytes();
    ["data:image/", "data:video/", "http://", "https://"]
        .iter()
        .any(|p| {
            prefix
                .get(..p.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(p.as_bytes()))
        })
        || (trimmed.len() >= 256
            && trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
}
fn media_key(key: &str) -> bool {
    matches!(
        key.trim()
            .to_ascii_lowercase()
            .replace(['_', '-'], "")
            .as_str(),
        "prompt"
            | "inputprompt"
            | "textprompt"
            | "description"
            | "query"
            | "lyrics"
            | "negativeprompt"
            | "positiveprompt"
            | "gptdescriptionprompt"
            | "prompten"
            | "finalprompt"
            | "finalzhprompt"
            | "origprompt"
            | "actualprompt"
            | "imageprompt"
            | "input"
    )
}

fn media_prompts<'a>(out: &mut Vec<(Role, &'a str)>, doc: &'a Map<String, Value>) {
    fn walk<'a>(
        out: &mut Vec<(Role, &'a str)>,
        seen: &mut HashSet<&'a str>,
        key: &str,
        node: &'a Value,
    ) {
        match node {
            Value::Object(fields) => {
                for (name, value) in fields {
                    walk(out, seen, name, value);
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk(out, seen, key, item);
                }
            }
            Value::String(value) if media_key(key) => {
                let text = value.trim();
                if !text.is_empty() && !media_payload(text) && seen.insert(text) {
                    out.push((Role::User, text));
                }
            }
            _ => (),
        }
    }
    let mut seen = HashSet::new();
    for (name, value) in doc {
        walk(out, &mut seen, name, value);
    }
}

fn gemini<'a>(out: &mut Vec<(Role, &'a str)>, doc: &'a Map<String, Value>) {
    let mut append = |node: &'a Value, default| {
        let r = match node["role"].as_str().unwrap_or("").trim() {
            "" => default,
            "user" => Role::User,
            "assistant" | "model" => Role::Assistant,
            _ => Role::Other,
        };
        content(out, r, &node["parts"]);
    };
    for key in ["systemInstruction", "system_instruction"] {
        if let Some(v) = doc.get(key) {
            append(v, Role::Other);
        }
    }
    if let Some(contents) = doc.get("contents") {
        match contents {
            Value::Array(items) => {
                for item in items {
                    append(item, Role::User);
                }
            }
            item => append(item, Role::User),
        }
    }
    for item in doc
        .get("instances")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
    {
        media_prompts(out, item);
    }
    for item in doc
        .get("requests")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
    {
        gemini(out, item);
    }
}

fn chat<'a>(out: &mut Vec<(Role, &'a str)>, doc: &'a serde_json::Map<String, Value>) {
    for m in doc
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = m["role"].as_str().unwrap_or("").trim();
        if !name.is_empty()
            && !name.eq_ignore_ascii_case("model")
            && let Some(r) = role(name)
        {
            content(out, r, &m["content"]);
        }
    }
}
pub(super) fn regions(body: Body<'_>, latest_only: bool) -> (Vec<Cow<'_, str>>, usize) {
    let mut out = vec![];
    match body {
        Body::SystemOne(text) => add(&mut out, Role::User, Some(text)),
        Body::Gemini(doc) => gemini(&mut out, doc),
        Body::Images(req) => {
            if !media_payload(&req.prompt) {
                add(&mut out, Role::User, Some(&req.prompt));
            }
        }
        Body::Messages(doc) | Body::Chat(doc) => {
            if matches!(body, Body::Messages(_))
                && let Some(v) = doc.get("system")
            {
                content(&mut out, Role::Other, v);
            }
            chat(&mut out, doc);
        }
        Body::AlphaSearch(doc) | Body::Embeddings(doc) => {
            chat(&mut out, doc);
            if out.is_empty() {
                if let Some(v) = doc.get("instructions") {
                    content(&mut out, Role::Other, v);
                }
                if let Some(v) = doc.get("input") {
                    responses(&mut out, v);
                }
            }
            if out.is_empty() {
                media_prompts(&mut out, doc);
            }
        }
        Body::Responses(doc) => {
            let frame = doc.get("type").and_then(Value::as_str).unwrap_or("").trim();
            if !frame.is_empty() && frame != "response.create" {
                return (vec![], 0);
            }
            let doc = if frame == "response.create" && doc.get("input").is_none_or(Value::is_null) {
                doc.get("response")
                    .and_then(Value::as_object)
                    .unwrap_or(doc)
            } else {
                doc
            };
            if let Some(v) = doc.get("instructions") {
                content(&mut out, Role::Other, v);
            }
            if let Some(v) = doc.get("input") {
                responses(&mut out, v);
            }
        }
    }
    if out.is_empty() {
        return (vec![], 0);
    }
    let last = out.iter().rposition(|(r, _)| *r == Role::User);
    let join = |segments: &[(Role, &str)]| {
        segments
            .iter()
            .map(|(_, s)| *s)
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    if latest_only && let Some(end) = last {
        let start = out[..end]
            .iter()
            .rposition(|(r, _)| *r != Role::User)
            .map_or(0, |i| i + 1);
        let mut count = 1;
        let mut regions = vec![Cow::Owned(join(&out[start..=end]))];
        if let Some(prev) = out[..start]
            .iter()
            .rposition(|(r, _)| *r == Role::Assistant)
        {
            let begin = out[..prev]
                .iter()
                .rposition(|(r, _)| *r != Role::Assistant)
                .map_or(0, |i| i + 1);
            count += prev - begin + 1;
            regions.push(Cow::Owned(join(&out[begin..=prev])));
        }
        (regions, count)
    } else {
        let (_, s) = out.remove(last.unwrap_or(out.len() - 1));
        let mut regions = vec![Cow::Borrowed(s)];
        if !out.is_empty() {
            regions.push(Cow::Owned(join(&out)));
        }
        (regions, out.len() + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gemini_batch_prioritizes_latest_turn_and_excludes_media_bytes() {
        let doc = json!({
            "system_instruction":{"parts":"rules"},
            "contents":{"parts":[{"text":"history"}]},
            "instances":[{"description":"image caption","negative_prompt":["image caption","https://example.test/media"]}],
            "requests":[{"contents":[{"role":"model","parts":[{"text":"previous reply"}]},
                {"parts":[{"text":"last question"},{"text":"more detail"},{"inlineData":{"data":"fixture"}}]}]}]
        });
        let body = Body::Gemini(doc.as_object().unwrap());
        let (all, count) = regions(body, false);
        assert_eq!(count, 6);
        assert_eq!(
            all,
            [
                "more detail",
                "rules\n\nhistory\n\nimage caption\n\nprevious reply\n\nlast question"
            ]
        );
        let (latest, count) = regions(body, true);
        assert_eq!(count, 2);
        assert_eq!(latest, ["last question\n\nmore detail", "previous reply"]);
    }
}
