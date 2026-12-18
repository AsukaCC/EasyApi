use axum::http::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Map, Value};

pub(super) const ENABLED: &str = "header_override_enabled";
pub(super) const MAPPING: &str = "header_overrides";

pub(super) fn eligible(platform: &str, kind: &str) -> bool {
    matches!(
        (platform, kind),
        ("anthropic" | "openai" | "grok", "apikey") | ("grok", "oauth")
    )
}

fn entry<'a>(name: &str, raw: &'a Value) -> Result<Option<(HeaderName, &'a str)>, &'static str> {
    let value = raw
        .as_str()
        .ok_or("header override values must be strings")?
        .trim();
    let name = name.trim();
    if name.is_empty() && value.is_empty() {
        return Ok(None);
    }
    if name.len() > 200 || value.len() > 8192 {
        return Err("header override exceeds length limit");
    }
    let name =
        HeaderName::from_bytes(name.as_bytes()).map_err(|_| "invalid override header name")?;
    if matches!(
        name.as_str(),
        "host"
            | "content-length"
            | "content-type"
            | "transfer-encoding"
            | "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "upgrade"
            | "authorization"
            | "x-api-key"
            | "x-goog-api-key"
            | "cookie"
            | "accept-encoding"
            | "session_id"
            | "conversation_id"
            | "x-codex-turn-state"
            | "x-codex-turn-metadata"
            | "chatgpt-account-id"
            | "x-claude-code-session-id"
            | "x-client-request-id"
            | "x-grok-conv-id"
            | "sec-websocket-key"
            | "sec-websocket-version"
            | "sec-websocket-extensions"
            | "sec-websocket-protocol"
            | "sec-websocket-accept"
            | "x-gateway"
            | "x-relay"
            | "x-provider"
            | "x-powered-by"
            | "x-server"
            | "x-request-source"
            | "via"
            | "forwarded"
    ) || name.as_str().contains("sub2api")
        || value.to_ascii_lowercase().contains("sub2api")
    {
        return Err("header override is not permitted");
    }
    HeaderValue::from_bytes(value.as_bytes()).map_err(|_| "invalid override header value")?;
    Ok(Some((name, value)))
}

pub(super) fn normalize(credentials: &mut Map<String, Value>) -> Result<bool, &'static str> {
    if credentials
        .get(ENABLED)
        .is_some_and(|v| !v.is_null() && !v.is_boolean())
    {
        return Err("header_override_enabled must be a boolean");
    }
    let Some(raw) = credentials.get_mut(MAPPING).filter(|v| !v.is_null()) else {
        return Ok(false);
    };
    let map = raw
        .as_object()
        .ok_or("header_overrides must be an object")?;
    if map.len() > 64 {
        return Err("header_overrides supports at most 64 entries");
    }
    let mut result = Map::new();
    for (name, value) in map {
        if let Some((name, value)) = entry(name, value)?
            && result.insert(name.to_string(), value.into()).is_some()
        {
            return Err("duplicate override header name");
        }
    }
    let changed = result != *map;
    *raw = result.into();
    Ok(changed)
}

pub(super) fn effective(credentials: &Map<String, Value>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if credentials.get(ENABLED).and_then(Value::as_bool) == Some(true)
        && let Some(entries) = credentials.get(MAPPING).and_then(Value::as_object)
    {
        for (name, value) in entries {
            if let Ok(Some((name, value))) = entry(name, value)
                && !value.is_empty()
                && let Ok(mut value) = HeaderValue::from_bytes(value.as_bytes())
            {
                value.set_sensitive(true);
                headers.insert(name, value);
            }
        }
    }
    headers
}

pub(super) fn project(credentials: &Map<String, Value>, visible: &mut Map<String, Value>) {
    if let Some(enabled) = credentials.get(ENABLED).and_then(Value::as_bool) {
        visible.insert(ENABLED.into(), enabled.into());
    }
    if let Some(entries) = credentials.get(MAPPING).and_then(Value::as_object) {
        let mapping: Map<_, _> = entries
            .iter()
            .filter_map(|(name, value)| {
                entry(name, value)
                    .ok()
                    .flatten()
                    .map(|(k, v)| (k.to_string(), v.into()))
            })
            .collect();
        visible.insert(MAPPING.into(), mapping.into());
    }
}
