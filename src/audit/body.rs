use axum::{body::Body, extract::Request, http::header};
use futures_util::{StreamExt, stream};
use http_body_util::{BodyExt, BodyStream, StreamBody};
use serde_json::Value;

const CAPTURE: usize = 256 * 1024;
const STORED: usize = 16 * 1024;

fn redact(value: &mut Value, depth: usize, token: Option<&str>) {
    if depth > 24 {
        *value = Value::from("<depth limit exceeded>");
        return;
    }
    match value {
        Value::Object(map) => {
            for (name, item) in map {
                let k: String = name
                    .chars()
                    .filter(|c| !matches!(c, '_' | '-' | '.' | ' '))
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                let sensitive = matches!(
                    k.as_str(),
                    "code"
                        | "codes"
                        | "pin"
                        | "cvv"
                        | "authorization"
                        | "cookie"
                        | "key"
                        | "proxykey"
                        | "customkey"
                        | "session"
                        | "loginusername"
                        | "sso"
                        | "ssorw"
                        | "pkey"
                        | "publickey"
                        | "alipaypublickey"
                        | "apiv3key"
                ) || [
                    "password",
                    "passwd",
                    "secret",
                    "token",
                    "apikey",
                    "accesskey",
                    "privatekey",
                    "otp",
                    "credentialvalue",
                    "sessionkey",
                    "serviceaccount",
                ]
                .iter()
                .any(|s| k.contains(s));
                if sensitive {
                    *item = Value::from("***");
                } else {
                    redact(item, depth + 1, token);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact(item, depth + 1, token);
            }
        }
        Value::String(text) if token.is_some_and(|t| text.contains(t)) => *text = "***".to_owned(),
        _ => {}
    }
}

fn display(raw: &[u8], ct: &str, token: Option<&str>) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let mut value: Value = match serde_json::from_slice(raw) {
        Ok(v) if ct.to_ascii_lowercase().contains("json") => v,
        _ => {
            return format!(
                "<non-json body omitted: {} bytes, content-type={}>",
                raw.len(),
                ct.split(';').next().unwrap_or("").trim()
            );
        }
    };
    redact(&mut value, 0, token);
    let mut text = value.to_string();
    if text.len() > STORED {
        text.truncate(text.floor_char_boundary(STORED));
        text.push_str("...<truncated>");
    }
    text
}

pub(super) async fn capture(req: &mut Request) -> String {
    let mut original = std::mem::take(req.body_mut());
    let mut prefix = Vec::new();
    // Replay the bounded prefix, then the untouched overflow, trailer or error frame.
    let (pending, oversize, complete) = loop {
        match original.frame().await {
            Some(Ok(frame)) => match frame.data_ref() {
                Some(data) if data.len() <= CAPTURE - prefix.len() => {
                    prefix.extend_from_slice(data)
                }
                Some(_) => break (Some(Ok(frame)), true, false),
                None => break (Some(Ok(frame)), false, true),
            },
            Some(Err(error)) => break (Some(Err(error)), false, false),
            None => break (None, false, true),
        }
    };
    let rendered = if oversize {
        "<body omitted: exceeds 262144 bytes>".to_owned()
    } else if complete {
        let ct = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let token = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split_once(' '))
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty());
        let key = req
            .headers()
            .get("x-api-key")
            .and_then(|v| v.to_str().ok())
            .filter(|v| !v.is_empty());
        let rendered = display(&prefix, ct, key.or(token));
        if let Some(token) = token {
            rendered.replace(token, "***")
        } else {
            rendered
        }
    } else {
        String::new()
    };
    let restored = BodyStream::new(Body::from(prefix))
        .chain(stream::iter(pending))
        .chain(BodyStream::new(original));
    *req.body_mut() = Body::new(StreamBody::new(restored));
    rendered
}
