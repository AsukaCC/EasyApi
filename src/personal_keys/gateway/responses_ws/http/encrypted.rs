//! Remember only digests of rejected reasoning and compaction payloads.
use axum::http::HeaderMap;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

pub(in super::super) type Hash = [u8; 32];
const MAX_SESSIONS: usize = 65536;
const MAX_DIGESTS: usize = 512;

fn digest(s: &str) -> Hash {
    Sha256::digest(s.as_bytes()).into()
}

pub(super) fn reasoning(item: &Value) -> bool {
    matches!(
        item["type"].as_str().map(str::trim),
        Some("reasoning" | "compaction" | "compaction_summary")
    )
}
pub(in super::super) fn rejected_code(error: &Value) -> bool {
    error["code"].as_str().is_some_and(|code| {
        code.trim()
            .eq_ignore_ascii_case("invalid_encrypted_content")
    })
}

fn ciphertext(item: &Value) -> Option<&str> {
    item["encrypted_content"].as_str().filter(|s| !s.is_empty())
}

fn items(input: &Value) -> &[Value] {
    input
        .as_array()
        .map_or_else(|| std::slice::from_ref(input), Vec::as_slice)
}

// JSON null here means the whole input field must be removed.
pub(in super::super) fn stripped(input: &Value, known: Option<&HashSet<Hash>>) -> Option<Value> {
    let mut changed = false;
    let mut kept = Vec::new();
    for (i, item) in items(input).iter().enumerate() {
        let matches = reasoning(item)
            && (item.get("encrypted_content").is_some()
                || item["type"].as_str().map(str::trim) == Some("reasoning")
                    && item.get("content") == Some(&Value::Null))
            && known
                .is_none_or(|hashes| ciphertext(item).is_some_and(|s| hashes.contains(&digest(s))));
        if !matches {
            if changed {
                kept.push(item.clone());
            }
            continue;
        }
        if !changed {
            kept.extend_from_slice(&items(input)[..i]);
            changed = true;
        }
        if item["type"].as_str().map(str::trim) == Some("reasoning") {
            let mut fields = item.as_object()?.clone();
            fields.remove("encrypted_content");
            if fields.get("content") == Some(&Value::Null) {
                fields.remove("content");
            }
            if fields.len() > 1 {
                kept.push(Value::Object(fields));
            }
        }
    }
    if !changed {
        return None;
    }
    if kept.is_empty() {
        Some(Value::Null)
    } else if input.is_array() {
        Some(Value::Array(kept))
    } else {
        kept.pop()
    }
}

fn with_input(
    mut body: Map<String, Value>,
    filtered: Value,
) -> serde_json::Result<Option<Vec<u8>>> {
    if filtered.is_null() {
        body.remove("input");
    } else {
        body.insert("input".into(), filtered);
    }
    Ok(Some(serde_json::to_vec(&body)?))
}

/// xAI accepts a repeat with the same credential when encrypted reasoning cannot be decoded.
pub(super) fn grok_retry_body(bytes: &[u8]) -> serde_json::Result<Option<Vec<u8>>> {
    let body: Map<String, Value> = serde_json::from_slice(bytes)?;
    let Some(input) = body.get("input") else {
        return Ok(None);
    };
    if !items(input).iter().any(|item| {
        item["type"].as_str().map(str::trim) == Some("reasoning")
            && item.get("encrypted_content").is_some()
    }) {
        return Ok(None);
    }
    match stripped(input, None) {
        Some(filtered) => with_input(body, filtered),
        None => Ok(None),
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub(in super::super) struct Session {
    key_id: String,
    group: String,
    seed: Hash,
}

pub(in super::super) use crate::personal_keys::gateway::openai_session::explicit_header;

pub(super) fn explicit<'a>(
    headers: &'a HeaderMap,
    body: &'a Map<String, Value>,
) -> Option<&'a str> {
    explicit_header(headers)
        .into_iter()
        .chain(body.get("prompt_cache_key").and_then(Value::as_str))
        .map(str::trim)
        .find(|s| !s.is_empty())
}

// Hash the stable Responses prefix without retaining prompts in the session map.
pub(in super::super) fn content_digest(
    model: &str,
    body: &Map<String, Value>,
    input: &Value,
) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"compat_cs_model=");
    h.update(model);
    if let Some(tools) = body
        .get("tools")
        .filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
    {
        h.update(b"|tools=");
        h.update(tools.to_string());
    }
    if let Some(s) = body
        .get("instructions")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        h.update(b"|instructions=");
        h.update(s);
    }
    if let Some(text) = input.as_str() {
        h.update(b"|input=");
        h.update(text);
        return h.finalize().into();
    }
    let mut prefix = true;
    for item in items(input) {
        if let Some(text) = item.as_str() {
            h.update(b"|first_user=");
            h.update(text);
            break;
        }
        let user = item["role"] == "user";
        if user || prefix && matches!(item["role"].as_str(), Some("system" | "developer")) {
            h.update(if user { "|first_user=" } else { "|system=" });
            if let Some(c) = item.get("content") {
                h.update(c.to_string());
            }
            if user {
                break;
            }
        } else {
            prefix = false;
        }
        if item["type"] == "input_text" {
            h.update(b"|first_user=");
            h.update(item["text"].as_str().unwrap_or_default());
            break;
        }
    }
    h.finalize().into()
}

impl Session {
    pub(super) fn from_request(
        headers: &HeaderMap,
        key_id: &str,
        group: Option<&str>,
        model: &str,
        body: &Map<String, Value>,
    ) -> Option<Self> {
        let input = body.get("input")?;
        if !items(input).iter().any(reasoning) {
            return None;
        }
        Some(Self::new(
            key_id,
            group,
            explicit(headers, body),
            model,
            body,
            input,
        ))
    }

    pub(in super::super) fn new(
        key_id: &str,
        group: Option<&str>,
        explicit: Option<&str>,
        model: &str,
        body: &Map<String, Value>,
        input: &Value,
    ) -> Self {
        Self::from_digest(
            key_id,
            group,
            explicit.map_or_else(|| content_digest(model, body, input), digest),
        )
    }

    pub(in super::super) fn from_digest(key_id: &str, group: Option<&str>, seed: Hash) -> Self {
        Self {
            key_id: key_id.into(),
            group: group.unwrap_or_default().into(),
            seed,
        }
    }
}

struct Entry {
    touched: Instant,
    hashes: HashSet<Hash>,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Session, Entry>,
    cleaned: Option<Instant>,
}

#[derive(Default)]
pub(in crate::personal_keys::gateway::responses_ws) struct History(Mutex<Cache>);

impl History {
    pub(super) fn filter(&self, session: &Session, input: &Value, ttl: Duration) -> Option<Value> {
        stripped(input, Some(&self.known(session, ttl)?))
    }

    pub(in super::super) fn known(
        &self,
        session: &Session,
        ttl: Duration,
    ) -> Option<HashSet<Hash>> {
        let mut cache = self.0.lock().unwrap();
        let entry = cache.entries.get(session)?;
        if entry.touched.elapsed() > ttl {
            cache.entries.remove(session);
            return None;
        }
        Some(entry.hashes.clone())
    }

    pub(super) fn repair(
        &self,
        session: &Session,
        bytes: &[u8],
        ttl: Duration,
    ) -> serde_json::Result<Option<Vec<u8>>> {
        let body: Map<String, Value> = serde_json::from_slice(bytes)?;
        let Some(input) = body.get("input") else {
            return Ok(None);
        };
        let Some(filtered) = stripped(input, None) else {
            return Ok(None);
        };
        self.remember(session, Self::digests(input), ttl);
        with_input(body, filtered)
    }

    pub(in super::super) fn digests(input: &Value) -> HashSet<Hash> {
        let mut hashes = HashSet::new();
        for s in items(input)
            .iter()
            .filter(|i| reasoning(i))
            .filter_map(ciphertext)
        {
            hashes.insert(digest(s));
            if hashes.len() == MAX_DIGESTS {
                break;
            }
        }
        hashes
    }

    pub(in super::super) fn remember(
        &self,
        session: &Session,
        hashes: HashSet<Hash>,
        ttl: Duration,
    ) {
        if !hashes.is_empty() {
            let mut cache = self.0.lock().unwrap();
            let now = Instant::now();
            if cache
                .cleaned
                .is_none_or(|at| now - at >= Duration::from_secs(60))
            {
                cache.entries.retain(|_, e| now - e.touched <= ttl);
                cache.cleaned = Some(now);
            }
            if cache.entries.len() >= MAX_SESSIONS
                && !cache.entries.contains_key(session)
                && let Some(key) = cache.entries.keys().next().cloned()
            {
                cache.entries.remove(&key);
            }
            let entry = cache
                .entries
                .entry(session.clone())
                .or_insert_with(|| Entry {
                    touched: now,
                    hashes: HashSet::new(),
                });
            if now - entry.touched > ttl {
                entry.hashes.clear();
            }
            entry.touched = now;
            for h in hashes {
                if entry.hashes.len() >= MAX_DIGESTS {
                    break;
                }
                entry.hashes.insert(h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn confirmed_rejection_filters_only_that_group_and_session_until_expiry() {
        let cache = History::default();
        let ttl = Duration::from_secs(60);
        let input = json!([{"type":"compaction","encrypted_content":"fixture-old"}]);
        let body =
            json!({"model":"gpt-4.1-mini","input":input,"prompt_cache_key":"fixture-session"});
        let group = |id| {
            Session::from_request(
                &HeaderMap::new(),
                "key-a",
                Some(id),
                "gpt-4.1-mini",
                body.as_object().unwrap(),
            )
            .unwrap()
        };
        let a = group("group-a");
        let b = group("group-b");
        let bytes = serde_json::to_vec(&body).unwrap();
        let repaired = cache.repair(&a, &bytes, ttl).unwrap().unwrap();
        let next: Value = serde_json::from_slice(&repaired).unwrap();
        assert!(next.get("input").is_none());
        assert_eq!(cache.filter(&a, &input, ttl), Some(Value::Null));
        assert!(cache.filter(&b, &input, ttl).is_none());
        assert!(
            cache
                .filter(
                    &a,
                    &json!([{"type":"compaction","encrypted_content":"fixture-new"}]),
                    ttl
                )
                .is_none()
        );
        cache.0.lock().unwrap().entries.get_mut(&a).unwrap().touched -=
            ttl + Duration::from_secs(1);
        assert!(cache.filter(&a, &input, ttl).is_none());
    }

    #[test]
    fn a_replayed_history_preserves_new_ciphertext_and_visible_reasoning() {
        let history = json!([
            {"type":"reasoning","id":"r","encrypted_content":"old","content":null,"summary":[]},
            {"type":"compaction","encrypted_content":"old"},
            {"type":"compaction_summary","encrypted_content":"new"},
            {"type":"reasoning","content":"visible"},
            {"type":"message","encrypted_content":"old"}
        ]);
        let known = HashSet::from([digest("old")]);
        let filtered = stripped(&history, Some(&known)).unwrap();
        assert_eq!(
            filtered,
            json!([
                {"type":"reasoning","id":"r","summary":[]},
                {"type":"compaction_summary","encrypted_content":"new"},
                {"type":"reasoning","content":"visible"},
                {"type":"message","encrypted_content":"old"}
            ])
        );
        assert!(stripped(&filtered, Some(&known)).is_none());
        assert_eq!(
            stripped(&json!({"type":"reasoning","content":null}), None),
            Some(Value::Null)
        );
    }
}
