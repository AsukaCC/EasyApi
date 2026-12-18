//! Project-scoped provider errors may carry account identities in error.details.
use super::{Account, count::Reply};
use axum::http::{HeaderValue, StatusCode, header};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static PROJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bprojects/[a-z0-9][a-z0-9._:-]*").unwrap());
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(consumer|project(?:[ _-]?(?:id|number))?)(\s*[:=]?\s*['"]?)[0-9]{6,}"#)
        .unwrap()
});

fn status_name(code: StatusCode) -> &'static str {
    match code.as_u16() {
        400 => "INVALID_ARGUMENT",
        401 => "UNAUTHENTICATED",
        403 => "PERMISSION_DENIED",
        404 => "NOT_FOUND",
        429 => "RESOURCE_EXHAUSTED",
        503 => "UNAVAILABLE",
        504 => "DEADLINE_EXCEEDED",
        500.. => "INTERNAL",
        _ => "UNKNOWN",
    }
}

impl Account {
    pub(crate) fn redact_error_text(&self, msg: &str) -> String {
        let msg = crate::accounts::sanitize_provider_message(msg);
        let msg = PROJECT.replace_all(&msg, "projects/***");
        let msg = EMAIL.replace_all(&msg, "***");
        let mut msg = NUMBER.replace_all(&msg, "${1}${2}***").into_owned();
        for id in [
            self.fields.credentials.get("project_id"),
            self.fields.credentials.get("antigravity_project_id"),
            self.fields
                .extra
                .as_ref()
                .and_then(|v| v.get("antigravity_project_id")),
        ]
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        {
            msg = msg.replace(id, "***");
        }
        msg
    }

    pub(crate) fn public_rejection(&self, reply: &mut Reply, personal_key: &str) -> Vec<u8> {
        let doc: Value = serde_json::from_slice(&reply.body).unwrap_or_default();
        let safe = |s: &str| !s.contains(personal_key) && !self.echoes_secret(s);
        let summary = [
            doc.pointer("/error/message"),
            doc.get("detail"),
            doc.get("message"),
            doc.get("error"),
        ]
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|s| !s.is_empty());
        let nested = summary.and_then(|s| serde_json::from_str::<Value>(s).ok());
        let message = match &nested {
            Some(n) if n.is_object() || n.is_array() => {
                n.pointer("/error/message").and_then(Value::as_str)
            }
            _ => summary,
        }
        .filter(|s| safe(s) && !s.trim_start().starts_with(['{', '[']));
        let message = message
            .map(|s| self.redact_error_text(s))
            .unwrap_or_else(|| {
                reply
                    .status
                    .canonical_reason()
                    .unwrap_or("Upstream request failed")
                    .into()
            });
        let status = doc
            .pointer("/error/status")
            .and_then(Value::as_str)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 64
                    && s.bytes().all(|c| c.is_ascii_uppercase() || c == b'_')
                    && safe(s)
                    && self.redact_error_text(s) == *s
            })
            .unwrap_or_else(|| status_name(reply.status));
        let code = doc
            .pointer("/error/code")
            .and_then(Value::as_i64)
            .filter(|v| *v != 0)
            .unwrap_or(i64::from(reply.status.as_u16()));
        let body = json!({"error":{"code":code,"status":status,"message":message}})
            .to_string()
            .into_bytes();
        crate::accounts::dispatch::passthrough::remove_private_headers(&mut reply.headers, |s| {
            !safe(s) || self.redact_error_text(s) != s
        });
        reply.request_id = reply
            .request_id
            .take()
            .filter(|s| safe(s) && self.redact_error_text(s) == *s);
        for name in ["etag", "content-length", "content-md5", "content-encoding"] {
            reply.headers.remove(name);
        }
        reply.headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        std::mem::replace(&mut reply.body, body)
    }
}
