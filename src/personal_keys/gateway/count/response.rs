use super::{Error, Result};
use serde_json::Value;

pub(in crate::personal_keys::gateway) async fn read(
    response: &mut reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>> {
    read_bounded(response, limit)
        .await
        .map_err(ReadFailure::gateway)
}

pub(in crate::personal_keys::gateway) enum ReadFailure {
    Transport(reqwest::Error),
    TooLarge,
}

impl ReadFailure {
    pub(in crate::personal_keys::gateway) fn gateway(self) -> Error {
        Error::new(
            502,
            "upstream_error",
            match self {
                Self::Transport(_) => "Failed to read response",
                Self::TooLarge => "Upstream response too large",
            },
        )
    }
}

pub(in crate::personal_keys::gateway) async fn read_bounded(
    response: &mut reqwest::Response,
    limit: usize,
) -> std::result::Result<Vec<u8>, ReadFailure> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(ReadFailure::Transport)? {
        if chunk.len() > limit - body.len() {
            return Err(ReadFailure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(in crate::personal_keys::gateway) fn upstream_message(body: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<Value>(body).ok()?;
    let text = |v: &Value| {
        let message = match v {
            Value::Null => return None,
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        (!message.trim().is_empty()).then_some(message)
    };
    text(&value["error"]["message"])
        .map(|message| {
            if message.trim_start().starts_with('{')
                && let Ok(nested) = serde_json::from_str::<Value>(&message)
                && let Some(inner) = text(&nested["error"]["message"])
            {
                return inner;
            }
            message
        })
        .or_else(|| text(&value["detail"]))
        .or_else(|| text(&value["message"]))
}

pub(in crate::personal_keys::gateway) fn compatibility_rejection(body: &[u8]) -> bool {
    upstream_message(body).is_some_and(|message| {
        let lower = message.to_ascii_lowercase();
        [
            "anthropic-beta",
            "beta feature",
            "requires beta",
            "thinking",
            "thought_signature",
            "signature",
            "tool_use",
            "tool_result",
            "tools",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
    })
}

pub(super) fn missing_endpoint(body: &[u8]) -> bool {
    upstream_message(body).is_some_and(|message| {
        let lower = message.to_ascii_lowercase();
        lower.contains("/v1/messages/count_tokens")
            || lower.contains("count_tokens") && lower.contains("not found")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reader_accepts_exact_limit_and_distinguishes_oversized_response() {
        let reply = || reqwest::Response::from(axum::http::Response::new("abc"));
        assert_eq!(read(&mut reply(), 3).await.ok().unwrap(), b"abc");
        let err = read(&mut reply(), 2).await.err().unwrap();
        assert_eq!(
            (err.0, err.1, err.2.as_str()),
            (502, "upstream_error", "Upstream response too large")
        );
    }

    #[test]
    fn compatibility_rejection_uses_only_the_reported_400_message() {
        for (body, expected) in [
            (r#"{"error":{"message":"Requires BETA opt-in"}}"#, true),
            (r#"{"detail":"unsupported THOUGHT_SIGNATURE"}"#, true),
            (r#"{"message":"invalid tool_result"}"#, true),
            (
                r#"{"error":{"message":"invalid input"},"detail":"tools"}"#,
                false,
            ),
            (r#"{"message":"unrelated beta announcement"}"#, false),
            ("not json", false),
        ] {
            assert_eq!(compatibility_rejection(body.as_bytes()), expected);
        }
    }

    #[test]
    fn count_endpoint_detection_checks_the_reported_message_only() {
        for (raw, expected) in [
            (
                r#"{"error":{"message":"Unknown /V1/MESSAGES/COUNT_TOKENS"}}"#,
                true,
            ),
            (
                r#"{"error":{"message":"{\"error\":{\"message\":\"count_tokens route not found\"}}"}}"#,
                true,
            ),
            (
                r#"{"message":"not found","detail":"count_tokens not found"}"#,
                true,
            ),
            (
                r#"{"error":{"message":"model not found"},"detail":"count_tokens not found"}"#,
                false,
            ),
            (r#"{"error":{"message":"count_tokens unavailable"}}"#, false),
            (r#"{"resource":"/v1/messages/count_tokens"}"#, false),
            ("not json", false),
        ] {
            assert_eq!(missing_endpoint(raw.as_bytes()), expected);
        }
    }
}
