use super::super::Account;
use axum::http::{HeaderMap, HeaderValue};
use serde_json::{Map, Value};

const NAME: &str = "x-opencode-session";

pub(super) fn official(account: &Account) -> bool {
    let url = &account.destination.url;
    url.scheme() == "https" && url.host_str() == Some("opencode.ai")
}

fn opencode_agent(raw: &str) -> HeaderValue {
    let version = raw.trim();
    let valid = version.len() <= 64
        && version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|v| v.is_ascii_digit()));
    let version = if valid { version } else { "1.19.6" };
    HeaderValue::from_str(&format!("opencode/{version}")).expect("numeric version")
}

fn session_value(raw: &str) -> Option<HeaderValue> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().count() > 255 || raw.bytes().any(|b| b < 32 || b == 127) {
        return None;
    }
    HeaderValue::from_bytes(raw.as_bytes()).ok()
}

pub(super) fn apply(
    account: &mut Account,
    headers: &HeaderMap,
    original: &Map<String, Value>,
    wire_key: Option<&str>,
    key_id: &str,
) {
    let opencode = account.opencode_go_plan || official(account);
    let chat = account.chat_session_id
        && account.protocol == crate::accounts::openai_ws::Protocol::Chat
        && !key_id.is_empty();
    if account.oauth.is_some() || !(opencode || chat) {
        return;
    }
    if opencode
        && !account
            .overrides
            .contains_key(axum::http::header::USER_AGENT)
    {
        account.overrides.insert(
            axum::http::header::USER_AGENT,
            opencode_agent(&std::env::var("OPENCODE_USER_AGENT_VERSION").unwrap_or_default()),
        );
    }
    let header = |name: &str| std::str::from_utf8(headers.get(name)?.as_bytes()).ok();
    let body_key = original
        .get("prompt_cache_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let metadata = original
        .get("metadata")
        .and_then(|v| v["user_id"].as_str())
        .map(str::trim);
    let nested = metadata
        .filter(|s| s.starts_with('{'))
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let user_id = nested
        .as_ref()
        .and_then(|v| v["session_id"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(metadata);
    let generate = account.opencode_go_plan || account.destination.url.path().contains("/zen/go");
    let hint = [
        header(NAME),
        super::encrypted::explicit_header(headers),
        header("x-claude-code-session-id"),
        body_key.or(user_id),
        wire_key,
    ]
    .into_iter()
    .flatten()
    .find_map(session_value);
    if chat
        && let Some(raw) = hint
            .as_ref()
            .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
    {
        use super::chat_bridge::cache::{isolate, session_header};
        let mut id = session_header(&isolate(key_id, raw));
        id.set_sensitive(true);
        account.overrides.insert("x-session-id", id);
    }
    if !opencode {
        return;
    }
    let value = hint
        .or_else(|| {
            account
                .overrides
                .get(NAME)
                .and_then(|h| std::str::from_utf8(h.as_bytes()).ok())
                .and_then(session_value)
        })
        .or_else(|| {
            generate.then(|| {
                HeaderValue::from_str(&uuid::Uuid::new_v4().to_string()).expect("UUID header")
            })
        });
    if let Some(mut value) = value {
        value.set_sensitive(true);
        account.overrides.insert(NAME, value);
    }
}

#[test]
fn opencode_agent_uses_only_numeric_versions() {
    assert_eq!(opencode_agent(" 1.20.0 "), "opencode/1.20.0");
    for raw in ["", "1.2", "1.2.3-beta", "1.2.3\nnext", "1..2"] {
        assert_eq!(opencode_agent(raw), "opencode/1.19.6");
    }
}
