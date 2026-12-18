//! Stream errors travel over HTTP 200. Classify the event independently of those headers.
use super::super::super::signals::Signals;
use super::super::{provider_error, rejection::Rejection};
use super::{Events, Result};
use crate::personal_keys::gateway::Error;
use axum::http::HeaderMap;
use serde_json::{Map, Value, json};
use std::time::SystemTime;

pub(in super::super) fn disconnected() -> Error {
    // A lost transport cannot prove that generation was rejected. Keep the receipt.
    provider_error(502).with_upstream_status(502)
}

fn status(event: &Value, signals: &Signals<'_>, combined: &str, kind: &str) -> u16 {
    if signals.context {
        return 400;
    }
    if signals.capacity {
        return 503;
    }
    for obj in [&event["response"]["error"], &event["error"], event] {
        for name in ["status_code", "status"] {
            let field = &obj[name];
            if let Some(code @ (401 | 403 | 429 | 503 | 529)) =
                field.as_u64().or_else(|| field.as_str()?.parse().ok())
            {
                return code as u16;
            }
        }
    }
    if combined.contains("rate_limit") {
        429
    } else if kind.contains("invalid_request") {
        400
    } else if ["authentication", "unauthorized", "invalid_api_key"]
        .iter()
        .any(|v| combined.contains(v))
    {
        401
    } else if ["permission", "forbidden", "access denied"]
        .iter()
        .any(|v| combined.contains(v))
    {
        403
    } else {
        502
    }
}

fn retryable(failed: bool, status: u16, code: &str, combined: &str, signals: &Signals<'_>) -> bool {
    if signals.context {
        return false;
    }
    if failed {
        return status == 429
            || signals.processing
            || ![
                "invalid_request",
                "content_policy",
                "policy",
                "safety",
                "high-risk cyber",
                "not allowed",
                "violat",
            ]
            .iter()
            .any(|m| combined.contains(m));
    }
    if combined.contains("cyber_policy") || combined.contains("high-risk cyber") {
        return false;
    }
    if matches!(status, 401 | 429 | 503 | 529) {
        return true;
    }
    if status == 403 {
        return matches!(
            code,
            "invalid_api_key"
                | "api_key_disabled"
                | "unauthorized"
                | "authentication_error"
                | "invalid_token"
                | "access_token_invalid"
                | "token_revoked"
                | "token_invalidated"
                | "invalid_credentials"
                | "credential_invalid"
                | "deactivated_workspace"
                | "workspace_deactivated"
                | "workspace_disabled"
                | "workspace_suspended"
                | "account_deactivated"
                | "account_disabled"
                | "account_suspended"
                | "organization_deactivated"
                | "organization_disabled"
                | "organization_suspended"
        );
    }
    signals.processing
        || ["temporary", "try again", "please retry"]
            .iter()
            .any(|m| signals.message.to_lowercase().contains(m))
}

pub(in super::super) struct Failure {
    bytes: Vec<u8>,
    message: String,
    semantic: u16,
    retry: bool,
    pub(in super::super) content_refusal: bool,
    processing: bool,
    pub(super) capacity: bool,
    context: bool,
}
impl Failure {
    pub(in super::super) fn parse(event: &Value, grok: bool) -> Result<Self> {
        let error = event["response"]["error"]
            .as_object()
            .or(event["error"].as_object());
        let fields: Map<_, _> = [
            "message",
            "type",
            "code",
            "param",
            "headers",
            "status",
            "status_code",
        ]
        .into_iter()
        .filter_map(|k| {
            error
                .and_then(|e| e.get(k))
                .or_else(|| event.get(k))
                .map(|v| (k.to_owned(), v.clone()))
        })
        .collect();
        let mut doc = json!({"error":fields});
        if grok {
            if doc["error"]["message"].is_null()
                && let Some(message) = event["response"]["error"]
                    .as_str()
                    .or(event["error"].as_str())
            {
                doc["error"]["message"] = message.into();
            }
            for name in ["category", "reason", "error_code"] {
                if let Some(value) = error
                    .and_then(|e| e.get(name))
                    .or_else(|| event.get(name))
                    .and_then(Value::as_str)
                {
                    doc["error"][name] = value.into();
                }
            }
        }
        let bytes = serde_json::to_vec(&doc)?;
        let content_refusal = grok
            && crate::accounts::grok_quota::content_rejection(
                &String::from_utf8_lossy(&bytes).to_lowercase(),
            );
        let signals = Signals::new(&bytes, &doc);
        let code = doc["error"]["code"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let kind = doc["error"]["type"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let combined = format!("{kind} {code} {}", signals.message.to_lowercase());
        let semantic = status(event, &signals, &combined, &kind);
        let retry = retryable(
            event["type"] == "response.failed",
            semantic,
            &code,
            &combined,
            &signals,
        );
        Ok(Self {
            bytes,
            semantic,
            retry,
            content_refusal,
            message: signals.message,
            processing: signals.processing,
            capacity: signals.capacity,
            context: signals.context,
        })
    }

    pub(in super::super) fn grok_status(event: &Value) -> Result<u16> {
        let failure = Self::parse(event, true)?;
        Ok(if failure.content_refusal {
            403
        } else if failure.semantic == 502
            && (super::super::encrypted::rejected_code(&event["error"])
                || super::super::encrypted::rejected_code(&event["response"]["error"]))
        {
            400
        } else {
            failure.semantic
        })
    }

    pub(in super::super) fn rate_limited(&self) -> bool {
        self.semantic == 429 && !self.content_refusal
    }

    // The event carries the failure. An HTTP 200 header snapshot alone does not
    // establish an exhausted Grok account or team window.
    pub(super) fn quota_error(&self, headers: &HeaderMap, cap: Option<i64>) -> Rejection {
        let mut error = provider_error(429).with_upstream_status(429);
        error.3 = super::super::rejection::checked_retry_after(
            self.semantic,
            self.capacity,
            headers,
            &serde_json::from_slice(&self.bytes).unwrap_or(Value::Null),
            cap,
            SystemTime::now(),
        );
        Rejection {
            error,
            switch: false,
            same_account: 0,
        }
    }

    fn transport(&self) -> u16 {
        if self.content_refusal {
            403
        } else if self.capacity {
            503
        } else if self.semantic == 429 {
            429
        } else {
            502
        }
    }

    pub(super) fn diagnostic(&self) -> Error {
        provider_error(self.transport()).with_upstream_status(self.transport())
    }

    pub(super) async fn early(
        &self,
        events: &Events<'_>,
        headers: &HeaderMap,
    ) -> Result<Option<Rejection>> {
        let semantic = self.semantic;
        if self.content_refusal {
            return Ok(Some(super::super::rejection::content_refusal(
                403,
                &self.message,
                events.account,
                &events.call.key,
            )));
        }
        if !(self.retry && self.capacity) {
            let rules = crate::settings::error_rules::active(&events.gateway.store).await?;
            if let Some(rule) = crate::settings::error_rules::matched(
                &rules,
                events.account.platform,
                semantic,
                &self.bytes,
            ) {
                let error = super::super::rejection::mapped_error(
                    rule,
                    semantic,
                    &self.message,
                    events.account,
                    &events.call.key,
                );
                return Ok(Some(Rejection {
                    error,
                    switch: false,
                    same_account: 0,
                }));
            }
        }
        if events.account.platform == "grok" && self.rate_limited() {
            return Ok(Some(self.quota_error(headers, events.call.retry_after_cap)));
        }
        if !self.retry || events.saw_usage {
            return Ok(None);
        }
        Ok(Some(self.retry_error(
            events.account,
            &events.call.key,
            headers,
            events.call.retry_after_cap,
        )))
    }

    pub(in super::super) fn buffered(
        &self,
        account: &crate::accounts::openai_ws::Account,
        key: &str,
        headers: &HeaderMap,
        billed: bool,
        cap: Option<i64>,
    ) -> Rejection {
        if self.content_refusal {
            return super::super::rejection::content_refusal(403, &self.message, account, key);
        }
        if account.platform == "grok" && self.rate_limited() {
            return self.quota_error(headers, cap);
        }
        if self.retry && !billed {
            return self.retry_error(account, key, headers, cap);
        }
        let (code, kind) = if self.capacity {
            (503, "server_error")
        } else {
            (502, "upstream_error")
        };
        let message = super::super::rejection::clean(&self.message, account, key);
        Rejection {
            error: Error::new(
                code,
                kind,
                message
                    .as_deref()
                    .unwrap_or("Upstream returned an invalid non-streaming response"),
            )
            .with_upstream_status(code),
            switch: false,
            same_account: 0,
        }
    }

    fn retry_error(
        &self,
        account: &crate::accounts::openai_ws::Account,
        key: &str,
        headers: &HeaderMap,
        cap: Option<i64>,
    ) -> Rejection {
        let semantic = self.semantic;
        let (transport, mut error) = if self.capacity {
            let message = super::super::rejection::clean(&self.message, account, key)
                .unwrap_or_else(|| {
                    "Upstream service is temporarily overloaded, please retry later".into()
                });
            (503, Error::new(503, "server_error", &message))
        } else if semantic == 429 {
            (429, provider_error(429))
        } else {
            (502, provider_error(502))
        };
        error = error.with_upstream_status(transport);
        error.3 = super::super::rejection::checked_retry_after(
            self.semantic,
            self.capacity,
            headers,
            &serde_json::from_slice(&self.bytes).unwrap_or(Value::Null),
            cap,
            SystemTime::now(),
        );
        error.6 = crate::personal_keys::gateway::recovery::Advice::read(
            semantic,
            &serde_json::from_slice(&self.bytes).unwrap_or(Value::Null),
            self.capacity,
            headers,
        );
        let pool = account.pool.as_ref();
        let same_account = if self.capacity {
            pool.map_or(1, |p| p.limit().min(1))
        } else if self.processing {
            pool.map_or(0, |p| p.limit())
        } else {
            pool.and_then(|p| p.retries(semantic)).unwrap_or(0)
        };
        Rejection {
            error,
            switch: true,
            same_account,
        }
    }
    pub(super) fn sanitize(&self, event: &mut Value, events: &Events<'_>, started: bool) {
        let failed = event["type"] == "response.failed";
        if self.content_refusal {
            let error = super::super::rejection::content_refusal(
                403,
                &self.message,
                events.account,
                &events.call.key,
            );
            let public = error.error.responses_body()["error"].clone();
            if failed && event["response"].is_object() {
                event["response"]["error"] = public;
                if let Some(obj) = event.as_object_mut() {
                    obj.remove("error");
                }
            } else {
                *event = json!({"type":"error","error":public});
            }
        }
        let nested = event["response"]["error"].is_object();
        let wrapped = event["error"].is_object();
        let field = if nested {
            &mut event["response"]["error"]
        } else if wrapped {
            &mut event["error"]
        } else {
            &mut *event
        };
        if events.account.platform == "openai"
            && events.account.passthrough
            && !self.capacity
            && let Some(public) =
                super::super::rejection::recovery_error(self.semantic, self.context, field)
        {
            *field = public;
        }
        if let Some(obj) = field.as_object_mut() {
            for name in ["message", "code", "type", "param"] {
                if let Some(v) = obj.get_mut(name) {
                    if let Some(public) = v.as_str().and_then(|s| {
                        super::super::rejection::clean(s, events.account, &events.call.key)
                    }) {
                        *v = Value::String(public);
                    } else {
                        obj.remove(name);
                    }
                }
            }
            if self.capacity
                && obj.get("code").and_then(Value::as_str).is_none_or(|c| {
                    matches!(
                        c.trim().to_ascii_lowercase().as_str(),
                        "server_is_overloaded" | "server_overloaded" | "slow_down" | ""
                    )
                })
            {
                obj.insert("code".into(), "server_error".into());
            }
            if failed
                && started
                && self.context
                && obj.get("code").and_then(Value::as_str) != Some("context_too_large")
            {
                obj.insert("type".into(), "invalid_request_error".into());
                obj.insert("code".into(), "context_length_exceeded".into());
            }
            if nested || wrapped {
                obj.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "type" | "code" | "message" | "param" | "status" | "status_code"
                    )
                });
            }
        }
        if failed && let Some(response) = event["response"].as_object_mut() {
            for name in [
                "instructions",
                "output",
                "usage",
                "metadata",
                "reasoning",
                "tools",
                "tool_choice",
                "parallel_tool_calls",
                "text",
                "truncation",
                "max_output_tokens",
                "incomplete_details",
            ] {
                response.remove(name);
            }
        }
    }
}
