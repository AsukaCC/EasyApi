//! Opaque upstream turn state for Responses HTTP bridge connections.
use super::{Ingress, http::encrypted, openai_ws::Account};
use axum::http::{HeaderMap, HeaderValue};
use hashlink::LruCache;
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) const HEADER: &str = "x-codex-turn-state";
const METADATA: &str = "x-codex-turn-metadata";
type Hash = [u8; 32];

fn digest(parts: &[&[u8]]) -> Hash {
    let mut h = Sha256::new();
    for part in parts {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    h.finalize().into()
}

fn nonempty(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

fn state(value: &HeaderValue, account: &Account, caller_key: &str) -> Option<HeaderValue> {
    let text = nonempty(value.to_str().ok()?)?;
    if account.echoes_credential(text) || text.contains(caller_key) {
        return None;
    }
    let mut value = HeaderValue::from_str(text).ok()?;
    value.set_sensitive(true);
    Some(value)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Metadata {
    thread_id: String,
    root_thread_id: String,
    request_kind: String,
}

pub(super) struct Handshake {
    session: Option<String>,
    origin_session: Option<String>,
    thread: Option<String>,
    window: Option<String>,
    subagent: Option<String>,
    metadata: Option<Metadata>,
    supplied: Option<HeaderValue>,
    pub(super) protocol_headers: HeaderMap,
    beta_features: Vec<HeaderValue>,
}

impl Handshake {
    pub(super) fn scheduler_session(
        &self,
        g: &super::Gateway,
        ingress: &Ingress,
        frame: &str,
        model: Option<&str>,
    ) -> Option<super::Session> {
        self.metadata
            .as_ref()
            .and_then(|m| nonempty(&m.root_thread_id))
            .or(self.session.as_deref())
            .or_else(|| self.metadata.as_ref().and_then(|m| nonempty(&m.thread_id)))
            .and_then(|s| super::Session::from_seed(g, s))
            .or_else(|| super::Session::from_routed_request(g, &HeaderMap::new(), frame, model))
            .or_else(|| {
                super::Session::from_seed(
                    g,
                    &format!(
                        "openai_ws_ingress:{}:{}:{}",
                        ingress.group.as_deref().unwrap_or(""),
                        ingress.user,
                        ingress.key
                    ),
                )
            })
    }

    pub(super) fn read(headers: &HeaderMap) -> Self {
        let field = |name| {
            headers
                .get(name)
                .and_then(|v: &HeaderValue| nonempty(v.to_str().ok()?))
        };
        let mut supplied = headers.get(HEADER).cloned();
        if let Some(value) = &mut supplied {
            value.set_sensitive(true);
        }
        Self {
            session: encrypted::explicit_header(headers).map(str::to_owned),
            origin_session: field("session-id")
                .or_else(|| field("session_id"))
                .map(str::to_owned),
            thread: field("thread-id").map(str::to_owned),
            window: field("x-codex-window-id")
                .and_then(|v| nonempty(v.split(':').next()?))
                .map(str::to_owned),
            subagent: field("x-openai-subagent").map(str::to_owned),
            metadata: field(METADATA).and_then(|s| serde_json::from_str(s).ok()),
            supplied,
            protocol_headers: {
                let mut selected = super::codex_adapter::client_headers(headers);
                for name in ["x-claude-code-session-id", "x-grok-conv-id"] {
                    if let Some(value) = headers.get(name) {
                        selected.insert(name, value.clone());
                    }
                }
                if let Some(id) = encrypted::explicit_header(headers).and_then(|id| id.parse().ok())
                {
                    selected.insert("session-id", id);
                }
                selected
            },
            beta_features: headers
                .get_all("x-codex-beta-features")
                .iter()
                .cloned()
                .collect(),
        }
    }

    pub(super) fn apply_beta_features(&self, account: &mut Account, caller_key: &str) {
        const HEADER: &str = "x-codex-beta-features";
        if account.platform != "openai" || account.overrides.contains_key(HEADER) {
            return;
        }
        for value in &self.beta_features {
            if let Ok(text) = value.to_str()
                && !text.trim().is_empty()
                && !text.contains(caller_key)
                && !account.echoes_credential(text)
            {
                account.overrides.append(HEADER, value.clone());
            }
        }
    }

    pub(super) fn encrypted_session(
        &self,
        key: &str,
        group: Option<&str>,
        model: &str,
        body: &Map<String, Value>,
        grok: bool,
    ) -> encrypted::Session {
        if grok {
            let scope = self
                .execution_scope(key, group, body, true)
                .unwrap_or_else(|| {
                    let content = encrypted::content_digest(
                        model,
                        body,
                        body.get("input").unwrap_or(&Value::Null),
                    );
                    digest(&[
                        b"grok-affinity",
                        model.trim().to_ascii_lowercase().as_bytes(),
                        &content,
                    ])
                });
            return encrypted::Session::from_digest(key, group, scope);
        }
        let explicit = self
            .session
            .as_deref()
            .or_else(|| nonempty(body.get("prompt_cache_key")?.as_str()?));
        encrypted::Session::new(
            key,
            group,
            explicit,
            model,
            body,
            body.get("input").unwrap_or(&Value::Null),
        )
    }

    fn execution_scope(
        &self,
        key: &str,
        group: Option<&str>,
        body: &Map<String, Value>,
        grok: bool,
    ) -> Option<Hash> {
        let fields = body.get("client_metadata");
        let field = |k: &str| nonempty(fields?.get(k)?.as_str()?);
        let body_meta: Option<Metadata> =
            field(METADATA).and_then(|s| serde_json::from_str(s).ok());
        let thread = self
            .thread
            .as_deref()
            .or_else(|| nonempty(&self.metadata.as_ref()?.thread_id))
            .or(self.window.as_deref())
            .or_else(|| field("thread_id"))
            .or_else(|| nonempty(&body_meta.as_ref()?.thread_id));
        let previous;
        let (kind, id) = if let Some(id) = thread {
            ("thread", id)
        } else {
            let conversation = self
                .protocol_headers
                .get("x-grok-conv-id")
                .filter(|_| grok)
                .and_then(|value| nonempty(value.to_str().ok()?));
            let session = self
                .session
                .as_deref()
                .or(conversation)
                .or_else(|| nonempty(body.get("prompt_cache_key")?.as_str()?));
            previous = if session.is_none() && grok {
                super::http::grok::previous_seed(body)
            } else {
                None
            };
            ("session", session.or(previous.as_deref())?)
        };
        let meta = self.metadata.as_ref().or(body_meta.as_ref());
        let request_kind = meta
            .map_or("", |m| m.request_kind.trim())
            .to_ascii_lowercase();
        let lane = match request_kind.as_str() {
            "" | "turn" | "prewarm" | "compaction" => {
                if meta.is_none_or(|m| m.thread_id.trim().is_empty()) {
                    self.subagent
                        .as_deref()
                        .or_else(|| field("x-openai-subagent"))
                        .map(|sub| format!("subagent={}", sub.to_ascii_lowercase()))
                        .unwrap_or_default()
                } else {
                    String::new()
                }
            }
            kind => format!("kind={kind}"),
        };
        Some(digest(&[
            key.as_bytes(),
            group.unwrap_or("").as_bytes(),
            kind.as_bytes(),
            id.as_bytes(),
            lane.as_bytes(),
        ]))
    }
}

struct Binding {
    owner: Hash,
    value: HeaderValue,
    saved: Instant,
}

struct Entries {
    values: LruCache<Hash, Binding>,
    origins: LruCache<Hash, (Hash, Instant)>,
    bytes: usize,
}

pub(super) struct Cache(Mutex<Entries>);

const MAX_ENTRIES: usize = 65_536;
const MAX_BYTES: usize = 24 * 1024 * 1024;

impl Default for Cache {
    fn default() -> Self {
        Self(Mutex::new(Entries {
            values: LruCache::new(MAX_ENTRIES),
            origins: LruCache::new(MAX_ENTRIES),
            bytes: 0,
        }))
    }
}

#[derive(Default)]
pub(super) struct Session {
    scope: Option<Hash>,
    origin: Option<Hash>,
    owner: Hash,
    pub(super) current: Option<HeaderValue>,
}

impl Cache {
    pub(super) fn begin(
        &self,
        ingress: &Ingress,
        route: &super::Selection,
        body: &Map<String, Value>,
        caller_key: &str,
        ttl: Duration,
        initial_account: bool,
    ) -> Session {
        let account = &route.account;
        let group = route.billing_group.as_deref();
        let headers = &ingress.turn_headers;
        let scope = headers
            .execution_scope(&ingress.key, group, body, false)
            .or_else(|| {
                let seed = encrypted::content_digest(
                    body.get("model")?.as_str()?,
                    body,
                    body.get("input")?,
                );
                Some(digest(&[
                    ingress.key.as_bytes(),
                    group.unwrap_or("").as_bytes(),
                    b"content",
                    &seed,
                ]))
            });
        let origin = headers
            .origin_session
            .as_deref()
            .map(|s| digest(&[ingress.key.as_bytes(), s.as_bytes()]));
        let (credential_owner, owner_tag) = account.credential_owner();
        let owner = digest(&[
            group.unwrap_or("").as_bytes(),
            credential_owner.as_bytes(),
            owner_tag,
            account.id.as_bytes(),
            &account.credential_tag,
            account.destination.url.as_str().as_bytes(),
        ]);
        // A client header accepted for the first account is not portable
        // across failover. The replacement can still use its own cached state.
        let supplied = headers
            .supplied
            .as_ref()
            .filter(|_| initial_account)
            .and_then(|v| state(v, account, caller_key));
        let mut entries = self.0.lock().unwrap();
        let foreign = origin
            .and_then(|k| entries.origins.get(&k))
            .is_some_and(|(saved, at)| *saved != owner && at.elapsed() < ttl);
        let cached = scope
            .and_then(|k| entries.values.get(&k))
            .filter(|b| b.saved.elapsed() < ttl);
        let current = match supplied {
            Some(value) => {
                let known_foreign = cached.is_some_and(|b| b.owner != owner && b.value == value);
                (!foreign && !known_foreign).then_some(value)
            }
            None => cached.filter(|b| b.owner == owner).map(|b| b.value.clone()),
        };
        Session {
            scope,
            origin,
            owner,
            current,
        }
    }

    pub(super) fn remember(
        &self,
        session: &mut Session,
        value: &HeaderValue,
        account: &Account,
        caller_key: &str,
    ) {
        let Some(value) = state(value, account, caller_key) else {
            return;
        };
        session.current = Some(value.clone());
        let now = Instant::now();
        let mut entries = self.0.lock().unwrap();
        if let Some(key) = session.origin {
            entries.origins.insert(key, (session.owner, now));
        }
        if let Some(key) = session.scope {
            if let Some(old) = entries.values.remove(&key) {
                entries.bytes -= old.value.len();
            }
            if value.len() > MAX_BYTES {
                return;
            }
            while entries.bytes + value.len() > MAX_BYTES || entries.values.len() >= MAX_ENTRIES {
                let (_, old) = entries
                    .values
                    .remove_lru()
                    .expect("nonempty turn state cache");
                entries.bytes -= old.value.len();
            }
            entries.bytes += value.len();
            entries.values.insert(
                key,
                Binding {
                    owner: session.owner,
                    value,
                    saved: now,
                },
            );
        }
    }
}
