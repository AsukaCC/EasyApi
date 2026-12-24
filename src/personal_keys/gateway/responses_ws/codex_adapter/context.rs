// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), modified for EasyApi.
//! Scope protocol metadata to the selected account, leaving user input and tool results intact.
use axum::http::{HeaderMap, HeaderValue};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::io;

const CROSS_ACCOUNT_IDENTITY_KEYS: &[&str] = &[
    "authorization",
    "Authorization",
    "cookie",
    "Cookie",
    "chatgpt-account-id",
    "chatgpt_account_id",
    "chatgptAccountId",
    "account_id",
    "accountId",
    "user_id",
    "userId",
    "chatgpt_user_id",
    "chatgptUserId",
    "access_token",
    "accessToken",
    "session_token",
    "sessionToken",
    "refresh_token",
    "refreshToken",
    "id_token",
    "idToken",
    "token",
    "cookies",
    "cookie_header",
    "cookieHeader",
    "cf_clearance",
];

const TURN_STATE_KEYS: &[&str] = &["turnState", "turn_state", "x-codex-turn-state"];

const ACCOUNT_BOUND_STATE_KEYS: &[&str] = &[
    "previous_response_id",
    "previousResponseId",
    "response_id",
    "responseId",
    "conversation",
];

const TURN_METADATA_KEYS: &[&str] = &["turnMetadata", "turn_metadata", "x-codex-turn-metadata"];

const CROSS_ACCOUNT_CLIENT_HEADERS: &[&str] = &[
    "session-id",
    "thread-id",
    "x-codex-window-id",
    "traceparent",
    "tracestate",
    "sentry-trace",
    "baggage",
    "x-openai-fedramp",
];

const INSTALLATION_ID_KEYS: &[&str] = &[
    "installation_id",
    "installationId",
    "x-codex-installation-id",
];

// WebSocket connections are pooled by account. Use the same stable identity for HTTP,
// WS and bridge requests, independent of bearer refreshes and client-provided IDs.
pub(super) fn installation_id(account_id: &str, overrides: &HeaderMap) -> String {
    if let Some(id) = overrides
        .get("x-codex-installation-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| uuid::Uuid::parse_str(s).is_ok())
    {
        return id.to_owned();
    }
    let mut digest = Sha256::new();
    digest.update(b"codex-key-account-installation-v1\0");
    for part in ["easyapi", account_id] {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part.as_bytes());
    }
    let hash = digest.finalize();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hash[..16]);
    // 沿用出站关联标识的 UUID 形状，值由种子确定，不按请求重新随机生成
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

fn scrub(metadata: &mut Map<String, Value>, changed_account: bool) {
    metadata.retain(|field, _| {
        let name = field.strip_prefix("ws_request_header_").unwrap_or(field);
        !CROSS_ACCOUNT_IDENTITY_KEYS.contains(&name)
            && !ACCOUNT_BOUND_STATE_KEYS.contains(&name)
            && !matches!(name, "x-api-key" | "api_key" | "parent_response_id")
            && !(changed_account
                && (TURN_STATE_KEYS.contains(&name)
                    || CROSS_ACCOUNT_CLIENT_HEADERS.contains(&name)
                    || matches!(
                        name,
                        "session_id"
                            | "thread_id"
                            | "window_id"
                            | "codexWindowId"
                            | "oai_client_session"
                            | "x-client-request-id"
                            | "x-codex-parent-thread-id"
                    )))
    });
}

fn project_metadata(fields: &mut Map<String, Value>, installation: &str, changed_account: bool) {
    scrub(fields, changed_account);
    for name in INSTALLATION_ID_KEYS {
        if let Some(value) = fields.get_mut(*name) {
            *value = installation.into();
        }
    }
    for name in TURN_METADATA_KEYS {
        if let Some(value) = fields.get_mut(*name) {
            if let Some(scoped) = value
                .as_str()
                .and_then(|raw| scope_turn_metadata(raw, installation, changed_account))
            {
                *value = scoped.into();
            } else {
                fields.remove(*name);
            }
        }
    }
}

pub(super) fn project_body(
    body: &mut Map<String, Value>,
    installation: &str,
    changed_account: bool,
    sampler: bool,
) {
    // The admission layer has already validated the active continuation. Never prune its
    // top-level previous_response_id here. Nested copies are untrusted client state.
    if !sampler && body.get("client_metadata").is_none_or(Value::is_null) {
        body.insert("client_metadata".to_owned(), Value::Object(Map::new()));
    }
    if let Some(fields) = body
        .get_mut("client_metadata")
        .and_then(Value::as_object_mut)
    {
        project_metadata(fields, installation, changed_account);
        if !sampler {
            fields.insert("x-codex-installation-id".into(), installation.into());
        }
    }
}

pub(super) fn project_headers(headers: &mut HeaderMap, installation: &str, changed_account: bool) {
    if changed_account {
        for key in CROSS_ACCOUNT_CLIENT_HEADERS.iter().chain(TURN_STATE_KEYS) {
            headers.remove(*key);
        }
        headers.remove("x-client-request-id");
        headers.remove("x-codex-parent-thread-id");
    }
    let name = "x-codex-turn-metadata";
    if let Some(raw) = headers.remove(name)
        && let Some(mut scoped) = raw
            .to_str()
            .ok()
            .and_then(|raw| scope_turn_metadata(raw, installation, changed_account))
            .and_then(|value| HeaderValue::from_str(&value).ok())
    {
        scoped.set_sensitive(true);
        headers.insert(name, scoped);
    }
    if !super::sampler(headers)
        && let Ok(mut value) = HeaderValue::from_str(installation)
    {
        value.set_sensitive(true);
        headers.insert("x-codex-installation-id", value);
    } else {
        headers.remove("x-codex-installation-id");
    }
}

fn serialize_ascii_turn_metadata(value: &Value) -> Option<String> {
    let mut bytes = Vec::new();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut bytes,
            AsciiTurnMetadataFormatter,
        ))
        .ok()?;
    String::from_utf8(bytes).ok()
}

fn scope_turn_metadata(raw: &str, installation_id: &str, changed_account: bool) -> Option<String> {
    let Ok(Value::Object(mut metadata)) = serde_json::from_str::<Value>(raw) else {
        return None;
    };
    scrub(&mut metadata, changed_account);
    for key in TURN_METADATA_KEYS {
        metadata.remove(*key);
    }
    for key in INSTALLATION_ID_KEYS {
        if metadata.contains_key(*key) {
            metadata.insert((*key).to_owned(), Value::String(installation_id.to_owned()));
        }
    }
    // Codex 的 turn metadata 同时承载于 HTTP header 与 WS client_metadata
    // 改写安装 ID 后仍须保持官方 to_ascii_json_string 的编码合同；普通
    // to_string 会把中文工作区路径还原成 UTF-8，触发上游 WS metadata 后 Close 1000
    serialize_ascii_turn_metadata(&Value::Object(metadata))
}

struct AsciiTurnMetadataFormatter;

impl serde_json::ser::Formatter for AsciiTurnMetadataFormatter {
    fn write_string_fragment<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let mut start = 0;
        for (index, ch) in fragment.char_indices() {
            if ch.is_ascii() {
                continue;
            }
            writer.write_all(&fragment.as_bytes()[start..index])?;
            for unit in ch.encode_utf16(&mut [0; 2]) {
                write!(writer, "\\u{unit:04x}")?;
            }
            start = index + ch.len_utf8();
        }
        writer.write_all(&fragment.as_bytes()[start..])
    }
}
