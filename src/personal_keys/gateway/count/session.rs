//! Read the client conversation identity before model or cache transformations.
use axum::http::HeaderMap;
use regex::Regex;
use serde_json::{Map, Value};
use std::{collections::BTreeSet, net::IpAddr, sync::LazyLock};

fn user_agent(raw: &str) -> String {
    static PRODUCT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([A-Za-z0-9._-]+)/[A-Za-z0-9._-]+").unwrap());
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?-u:\bv?\d+(?:\.\d+){1,3}\b)").unwrap());
    let products: BTreeSet<_> = PRODUCT
        .captures_iter(raw)
        .map(|m| m[1].to_ascii_lowercase())
        .collect();
    if products.is_empty() {
        VERSION
            .replace_all(&raw.to_lowercase(), "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        products.into_iter().collect::<Vec<_>>().join("+")
    }
}

fn blocks(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[derive(Default)]
struct ContentHash {
    hash: xxhash_rust::xxh64::Xxh64,
    has_bytes: bool,
}
impl ContentHash {
    fn push_str(&mut self, text: &str) {
        self.hash.update(text.as_bytes());
        self.has_bytes |= !text.is_empty();
    }
    fn key(&self) -> String {
        bigdecimal::num_bigint::BigUint::from(self.hash.digest()).to_str_radix(36)
    }
}

fn content(value: &Value, target: &mut ContentHash) {
    if let Some(text) = value.as_str() {
        target.push_str(text);
    } else {
        for part in blocks(value).filter(|p| p["type"] == "text") {
            target.push_str(part["text"].as_str().unwrap_or_default());
        }
    }
}

pub(super) fn tag(
    keys: &crate::auth::keys::Keys,
    body: &Map<String, Value>,
    headers: &HeaderMap,
    peer: Option<IpAddr>,
    key_id: &str,
) -> Vec<u8> {
    use crate::accounts::dispatch::capacity::session_tag;
    if let Some(raw) = super::super::claude_client::metadata_user_id(body).map(str::trim) {
        if let Some((_, id)) = raw
            .rsplit_once("_session_")
            .filter(|_| !raw.starts_with('{'))
        {
            return session_tag(keys, id);
        }
        if let Ok(fields) = serde_json::from_str::<Map<String, Value>>(raw)
            && let Some(id) = fields
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("session_id"))
                .and_then(|(_, v)| v.as_str())
        {
            return session_tag(keys, id);
        }
    }
    let messages = body.get("messages").unwrap_or(&Value::Null);
    let system = body.get("system").unwrap_or(&Value::Null);
    let mut text = ContentHash::default();
    if let Some(msg) = blocks(messages)
        .find(|m| blocks(&m["content"]).any(|p| p["cache_control"]["type"] == "ephemeral"))
    {
        content(&msg["content"], &mut text);
    }
    if !text.has_bytes {
        for part in blocks(system).filter(|p| p["cache_control"]["type"] == "ephemeral") {
            text.push_str(part["text"].as_str().unwrap_or_default());
        }
    }
    if !text.has_bytes {
        let agent = headers
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        text.push_str(&format!(
            "{}:{}:{key_id}|",
            peer.map(|ip| ip.to_string()).unwrap_or_default(),
            user_agent(agent)
        ));
        if let Some(s) = system.as_str() {
            text.push_str(s);
        }
        for part in blocks(system) {
            text.push_str(part["text"].as_str().unwrap_or_default());
        }
        for msg in blocks(messages) {
            if let Some(parts) = msg.get("content") {
                content(parts, &mut text);
            } else {
                for part in blocks(&msg["parts"]) {
                    text.push_str(part["text"].as_str().unwrap_or_default());
                }
            }
        }
    }
    session_tag(keys, &text.key())
}
