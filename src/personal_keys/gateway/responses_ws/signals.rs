//! Provider diagnostics shared by the HTTP and WebSocket Responses transports.
use super::super::count::response;
use super::{Account, Error, Gateway, Result};
use crate::accounts::openai_health;
use axum::http::HeaderMap;
use serde_json::Value;

fn context_limit(text: &str) -> bool {
    let exceeded = ["exceed", "too large", "too long"]
        .iter()
        .any(|s| text.contains(s));
    [
        "context_too_large",
        "context_length_exceeded",
        "maximum context length",
        "max context length",
    ]
    .iter()
    .any(|s| text.contains(s))
        || exceeded
            && (text.contains("context window")
                || text.contains("context length")
                || text.contains("token limit") && text.contains("context"))
}

pub(in crate::personal_keys::gateway) fn capacity_message(s: &str) -> bool {
    [
        "server is overloaded",
        "servers are overloaded",
        "servers are currently overloaded",
    ]
    .iter()
    .any(|p| s.contains(p))
}

pub(super) struct Signals<'a> {
    json: &'a Value,
    raw: String,
    pub message: String,
    pub capacity: bool,
    pub context: bool,
    pub processing: bool,
}

impl<'a> Signals<'a> {
    pub(super) fn new(bytes: &[u8], json: &'a Value) -> Self {
        let raw_text = String::from_utf8_lossy(bytes).to_lowercase();
        let message = response::upstream_message(bytes).unwrap_or_default();
        let messages: Vec<String> = [
            &json["error"]["message"],
            &json["response"]["error"]["message"],
            &json["message"],
        ]
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::to_lowercase)
        .chain(std::iter::once(message.to_lowercase()))
        .chain(json.is_null().then(|| raw_text.clone()))
        .collect();
        let codes = [
            &json["response"]["error"]["code"],
            &json["error"]["code"],
            &json["code"],
        ]
        .into_iter()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .collect::<Vec<_>>();
        let context =
            context_limit(&raw_text) || messages.iter().chain(&codes).any(|s| context_limit(s));
        let capacity_codes = [
            "server_is_overloaded",
            "server_overloaded",
            "slow_down",
            "model_capacity_exceeded",
            "model_at_capacity",
        ];
        let capacity = codes.iter().any(|s| capacity_codes.contains(&s.as_str()))
            || messages.iter().any(|s| {
                capacity_message(s)
                    || s.contains("selected model is at capacity")
                    || capacity_codes.iter().any(|p| s.contains(p))
            });
        let processing = messages.iter().any(|s| {
            s.contains("an error occurred while processing your request")
                || s.contains("selected model is at capacity")
                || s.contains("you can retry your request")
                    && s.contains("request id")
                    && s.contains("help.openai.com")
        });
        Self {
            json,
            raw: raw_text,
            message,
            capacity,
            context,
            processing,
        }
    }

    pub(super) fn transient_status(&self, status: u16) -> bool {
        matches!(status, 500 | 502..=504 | 520..=524)
            || status == 400 && (self.processing || self.capacity)
    }

    pub(super) fn should_observe(&self, account: &Account, status: u16) -> bool {
        self.transient_status(status)
            || account.platform == "openai"
                && account.oauth.is_some()
                && matches!(status, 401 | 403 | 429)
    }

    pub(super) fn ws_status(&self) -> Option<u16> {
        let nested = &self.json["response"]["error"];
        let flat = &self.json["error"];
        for error in [nested, flat] {
            for key in ["status_code", "status"] {
                let value = &error[key];
                if let Some(n) = value
                    .as_i64()
                    .or_else(|| value.as_str()?.parse().ok())
                    .filter(|&n| n != 0)
                {
                    let status = u16::try_from(n).ok()?;
                    return (self.transient_status(status) || matches!(status, 403 | 429))
                        .then_some(status);
                }
            }
        }
        let field = |k: &str| {
            [nested, flat]
                .into_iter()
                .filter_map(|e| e[k].as_str())
                .map(str::trim)
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_lowercase()
        };
        let code = field("code");
        if matches!(
            code.as_str(),
            "usage_limit_reached"
                | "model_rate_limit_exceeded"
                | "model_quota_exhausted"
                | "model_usage_limit_reached"
        ) {
            return Some(429);
        }
        if self.capacity || matches!(code.as_str(), "server_is_overloaded" | "slow_down") {
            return Some(503);
        }
        [code, field("type")]
            .iter()
            .any(|s| {
                ["server_error", "upstream_error", "internal_error"]
                    .iter()
                    .any(|tag| s.contains(tag))
            })
            .then_some(500)
    }

    pub(super) fn record_activity(&self, g: &Gateway, account: &Account) {
        if !self.capacity {
            g.store
                .2
                .ollama_activity
                .record(&account.id, &account.ollama_usage_group);
        }
    }

    pub(super) async fn observe(
        &self,
        g: &Gateway,
        account: &Account,
        status: u16,
        headers: &HeaderMap,
    ) -> Result<bool> {
        self.record_activity(g, account);
        if self.context {
            return Ok(false);
        }
        let advice =
            super::super::recovery::read(status, self.json, self.capacity, headers);
        if account.platform == "openai" {
            let model_only = [
                &self.json["error"],
                &self.json["response"]["error"],
                self.json,
            ]
            .iter()
            .any(|e| {
                ["type", "code"].iter().any(|&field| {
                    matches!(
                        e[field].as_str(),
                        Some(
                            "model_quota_exhausted"
                                | "model_usage_limit_reached"
                                | "model_rate_limit_exceeded"
                                | "model_not_supported"
                                | "unsupported_model"
                        )
                    )
                })
            });
            if model_only {
                g.openai.ws.transient.cool_model(
                    &account.transient_key,
                    advice.after.map_or(60, |d| d.as_secs()),
                );
                return Ok(true);
            }
            if self.capacity {
                g.openai.ws.transient.capacity_failure(&account.id);
                return Ok(false);
            }
            if advice.reason == super::super::recovery::Reason::Service {
                return Ok(false);
            }
        }
        let disabled = openai_health::observe(
            &g.store,
            account,
            openai_health::Rejection {
                status,
                headers,
                raw: &self.raw,
                json: self.json,
                message: &self.message,
                capacity: self.capacity,
            },
        )
        .await
        .map_err(|_| Error::storage())?;
        if !disabled
            && !(status == 429 && account.parent_credential.is_some())
            && !self.capacity
            && self.transient_status(status)
            && account
                .pool
                .as_ref()
                .and_then(|p| p.retries(status))
                .is_none()
        {
            g.openai.ws.transient
                .fail(&account.transient_key, std::time::Instant::now());
        }
        Ok(disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn websocket_explicit_status_precedes_error_type() {
        for (body, expected) in [
            (
                json!({"response":{"error":{"status":"502","code":"anything"}}}),
                Some(502),
            ),
            (
                json!({"error":{"status_code":529,"code":"server_error"}}),
                None,
            ),
            (json!({"error":{"code":"upstream_error"}}), Some(500)),
            (json!({"error":{"type":"invalid_request_error"}}), None),
            (
                json!({"error":{"status":400,"message":"Selected model is at capacity"}}),
                Some(400),
            ),
            (
                json!({"error":{"status":400,"message":"invalid input"}}),
                None,
            ),
        ] {
            let bytes = serde_json::to_vec(&body).unwrap();
            let signal = Signals::new(&bytes, &body);
            assert_eq!(signal.ws_status(), expected);
        }
    }
}
