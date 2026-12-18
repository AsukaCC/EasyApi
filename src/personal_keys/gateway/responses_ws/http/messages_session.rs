//! Session identity and latest-turn continuation for OpenAI API-key Messages requests.
use super::{chat_bridge::cache::automatic, encrypted, paid};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use hashlink::LruCache;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

mod digest;
use digest::Chain;
pub(super) mod replay;

#[cfg(test)]
mod tests;

fn metadata_seed(body: &Map<String, Value>) -> Option<String> {
    let raw = crate::personal_keys::gateway::claude_client::metadata_user_id(body)?.trim();
    let fields: Map<String, Value>;
    let (device, account, session) = if raw.starts_with('{') {
        fields = serde_json::from_str(raw).ok()?;
        let field = |name: &str| {
            fields
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .and_then(|(_, v)| v.as_str())
                .unwrap_or("")
                .trim()
        };
        (
            field("device_id"),
            field("account_uuid"),
            field("session_id"),
        )
    } else {
        let (device, rest) = raw.strip_prefix("user_")?.split_once("_account_")?;
        let (account, session) = rest.split_once("_session_")?;
        (device, account, session)
    };
    if session.is_empty() {
        return None;
    }
    let hash = Sha256::digest(format!("anthropic-metadata|{device}|{account}|{session}"));
    Some(format!("anthropic-metadata-{}", hex::encode(&hash[..8])))
}

fn anchors(blocks: Option<&Value>) -> impl Iterator<Item = &str> {
    blocks
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let text = b["text"].as_str()?.trim();
            (b["type"] == "text"
                && b["cache_control"]["type"].as_str().map(str::trim) == Some("ephemeral")
                && !text.is_empty())
            .then_some(text)
        })
}

pub(in crate::personal_keys::gateway) enum Identity {
    Explicit(String),
    Anchor(String),
    History(Chain),
}

impl Identity {
    pub(in crate::personal_keys::gateway) fn read(
        raw: &[u8],
        body: &Map<String, Value>,
        headers: &HeaderMap,
    ) -> Option<Self> {
        if let Some(explicit) = encrypted::explicit(headers, body) {
            return Some(Self::Explicit(explicit.to_owned()));
        }
        if let Some(anchor) = anchor_seed(body) {
            return Some(Self::Anchor(anchor));
        }
        Chain::parse(raw).map(Self::History)
    }
}

fn anchor_seed(body: &Map<String, Value>) -> Option<String> {
    if let Some(seed) = metadata_seed(body) {
        return Some(seed);
    }
    let mut parts = anchors(body.get("system"))
        .map(|s| format!("system:{s}"))
        .collect::<Vec<_>>();
    let mut user = None;
    for msg in body.get("messages")?.as_array()? {
        match msg["role"].as_str() {
            Some("assistant") => {
                parts.extend(anchors(msg.get("content")).map(|s| format!("assistant:{s}")))
            }
            Some("user") if user.is_none() => user = anchors(msg.get("content")).next(),
            _ => (),
        }
    }
    if let Some(user) = user {
        parts.push(format!("user_anchor:{user}"));
    }
    if parts.is_empty() {
        return None;
    }
    let hash = Sha256::digest(format!("anthropic-cache:{}", parts.join("\n")));
    Some(format!("anthropic-cache-{}", hex::encode(&hash[..16])))
}

const MAX_SESSIONS: usize = 16_384;

#[derive(Default)]
pub(in super::super) struct Cache {
    entries: Arc<Mutex<Bindings>>,
    digests: Arc<digest::Index>,
}
struct Bindings {
    values: LruCache<[u8; 32], Binding>,
    version: u64,
    retired: u64,
    state_bytes: usize,
}
impl Default for Bindings {
    fn default() -> Self {
        Self {
            values: LruCache::new(MAX_SESSIONS),
            version: 0,
            retired: 0,
            state_bytes: 0,
        }
    }
}
struct Binding {
    state: Option<HeaderValue>,
    version: u64,
    previous: Option<String>,
    disabled: bool,
    updated: Instant,
}
pub(super) struct Turn {
    oauth: bool,
    state: Option<HeaderValue>,
    entries: Arc<Mutex<Bindings>>,
    key: [u8; 32],
    version: Option<u64>,
    started: u64,
    pub(super) previous: Option<String>,
    disabled: bool,
    digest: Option<digest::Match>,
}
impl Cache {
    pub(super) fn session(
        &self,
        identity: &Identity,
        account: &str,
        model: &str,
        caller: &str,
        ttl: Duration,
    ) -> Option<(String, Option<Turn>)> {
        if !automatic(model) {
            return match identity {
                Identity::Explicit(key) => Some((key.clone(), None)),
                _ => None,
            };
        }
        let (seed, digest) = match identity {
            Identity::Explicit(key) | Identity::Anchor(key) => (key.clone(), None),
            Identity::History(chain) => {
                let matched = self.digests.resolve(account, caller, chain, ttl);
                (matched.seed.clone(), Some(matched))
            }
        };
        let mut turn = self.begin(account, caller, &seed, ttl);
        turn.digest = digest;
        Some((seed, Some(turn)))
    }

    pub(super) fn begin(&self, account: &str, caller: &str, seed: &str, ttl: Duration) -> Turn {
        let mut hash = Sha256::new();
        for part in [account, caller, seed] {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part);
        }
        let key = hash.finalize().into();
        let mut entries = self.entries.lock().unwrap();
        if entries
            .values
            .peek(&key)
            .is_some_and(|b| b.updated.elapsed() >= ttl)
            && let Some(expired) = entries.values.remove(&key)
        {
            entries.retired = entries.retired.max(expired.version);
            entries.state_bytes -= expired.state.as_ref().map_or(0, |v| v.len());
        }
        let started = entries.version;
        let state = entries.values.get(&key);
        Turn {
            oauth: false,
            state: state.and_then(|s| s.state.clone()),
            entries: Arc::clone(&self.entries),
            key,
            started,
            disabled: state.is_some_and(|s| s.disabled),
            version: state.map(|s| s.version),
            previous: state.and_then(|s| s.previous.clone()),
            digest: None,
        }
    }
}

const STATE_BUDGET: usize = 24 * 1024 * 1024;
impl Turn {
    pub(super) fn oauth(&mut self) {
        self.oauth = true;
    }
    pub(super) fn request_state(&self) -> Option<&HeaderValue> {
        self.state.as_ref()
    }
    pub(super) fn response_state(&mut self, value: &HeaderValue) {
        let raw = value.as_bytes().trim_ascii();
        if raw.is_empty() || raw.len() > STATE_BUDGET {
            return;
        }
        if let Ok(mut state) = HeaderValue::from_bytes(raw) {
            state.set_sensitive(true);
            self.state = Some(state);
            if let Some(version) = self.publish(None, false) {
                self.version = Some(version);
            }
        }
    }
    fn publish(&self, id: Option<&str>, disabled: bool) -> Option<u64> {
        let mut entries = self.entries.lock().unwrap();
        let current = entries.values.peek(&self.key).map(|b| b.version);
        if current != self.version || current.is_none() && self.started < entries.retired {
            // A newer binding may already have been evicted while this request was running.
            return None;
        }
        if let Some(old) = entries.values.remove(&self.key) {
            entries.state_bytes -= old.state.as_ref().map_or(0, HeaderValue::len);
        }
        let bytes = self.state.as_ref().map_or(0, HeaderValue::len);
        while entries.values.len() == entries.values.capacity()
            || entries.state_bytes + bytes > STATE_BUDGET
        {
            let Some((_, old)) = entries.values.remove_lru() else {
                break;
            };
            entries.retired = entries.retired.max(old.version);
            entries.state_bytes -= old.state.as_ref().map_or(0, HeaderValue::len);
        }
        entries.state_bytes += bytes;
        entries.version += 1;
        let version = entries.version;
        entries.values.insert(
            self.key,
            Binding {
                version,
                disabled,
                previous: id.filter(|_| !disabled && !self.oauth).map(str::to_owned),
                state: self.state.clone(),
                updated: Instant::now(),
            },
        );
        if id.is_some()
            && let Some(digest) = &self.digest
        {
            digest.commit();
        }
        Some(version)
    }
    fn bind(&self, id: &str) {
        self.publish(Some(id), self.disabled);
    }

    pub(super) fn accept(&self, resp: &Value) {
        if matches!(resp["status"].as_str(), Some("completed" | "incomplete"))
            && let Ok(id) = paid::response_id(&resp["id"])
        {
            self.bind(id);
        }
    }

    pub(super) fn reject(&mut self, disabled: bool) {
        self.previous = None;
        self.disabled = disabled;
        if let Some(version) = self.publish(None, disabled) {
            self.version = Some(version);
        }
    }
}

pub(super) fn latest(items: &[Value]) -> usize {
    let Some((last, rest)) = items.split_last() else {
        return 0;
    };
    let mut start = rest.len();
    if last["type"] != "function_call_output"
        && !(last["type"] == "message" && last["role"] == "user")
    {
        return start;
    }
    while start > 0 && items[start - 1]["type"] == "function_call_output" {
        start -= 1;
    }
    let mut needed: HashSet<_> = items[start..]
        .iter()
        .filter(|v| v["type"] == "function_call_output")
        .filter_map(|v| v["call_id"].as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    for (i, item) in items[..start].iter().enumerate().rev() {
        if needed.is_empty() {
            break;
        }
        if item["type"] == "function_call"
            && item["call_id"]
                .as_str()
                .is_some_and(|id| needed.remove(id.trim()))
        {
            start = i;
        }
    }
    start
}

pub(super) fn activity(raw: &[u8]) -> bool {
    let Ok(doc) = serde_json::from_slice::<Value>(raw) else {
        let text = raw.trim_ascii_start();
        return text.starts_with(b"{")
            || text.starts_with(b"[")
            || text.starts_with(b"data:")
            || text.starts_with(b"event:");
    };
    [&doc, &doc["response"], &doc["error"]]
        .into_iter()
        .any(|v| {
            super::stream::has_usage(&v["usage"])
                || !super::super::http_bridge::no_meter_or_output(v)
                || v.get("choices")
                    .is_some_and(|a| !a.is_null() && !a.as_array().is_some_and(Vec::is_empty))
                || v.get("output")
                    .is_some_and(|out| !out.is_null() && !out.as_array().is_some_and(Vec::is_empty))
                || v.get("delta").is_some_and(|d| !d.is_null())
        })
}

// Return whether this session should disable continuation, or None for unrelated failures.
pub(super) fn rejected(status: StatusCode, raw: &[u8]) -> Option<bool> {
    if !matches!(status, StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND) {
        return None;
    }
    let value = serde_json::from_slice::<Value>(raw).unwrap_or_default();
    let raw = String::from_utf8_lossy(raw);
    let fields = [
        value["error"]["code"].as_str(),
        value["error"]["message"].as_str(),
        value["error"].as_str(),
        value["message"].as_str(),
        value.as_str(),
        value.is_null().then_some(raw.as_ref()),
    ];
    let mut missing = false;
    for field in fields.into_iter().flatten() {
        let msg = field.trim().to_ascii_lowercase();
        if status == StatusCode::BAD_REQUEST
            && msg.contains("previous_response_id")
            && [
                "unsupported parameter",
                "only supported on responses websocket",
                "not supported",
                "is not available for this user",
                "requires an openai api-key account",
            ]
            .iter()
            .any(|s| msg.contains(s))
        {
            return Some(true);
        }
        missing |= msg.contains("previous_response_not_found")
            || msg == "previous_response_id is not available for this user"
            || msg.contains("previous response") && msg.contains("not found")
            || msg.contains("unsupported parameter") && msg.contains("previous_response_id");
    }
    missing.then_some(false)
}
