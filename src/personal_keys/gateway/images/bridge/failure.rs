//! Map Responses tool rejections to the public Images error contract.
use super::super::{Account, Error};
use crate::personal_keys::gateway::responses_ws::http::rejection::Rejection;
use serde_json::{Value, json};

pub(in crate::personal_keys::gateway::images) struct Failure {
    status: u16,
    body: Value,
    empty: bool,
}

impl Failure {
    pub(in crate::personal_keys::gateway::images) fn server_error(&self) -> bool {
        self.status >= 500
    }

    pub(super) fn empty() -> Self {
        Self {
            status: 502,
            body: json!({"type":"upstream_error","message":"upstream did not return image output"}),
            empty: true,
        }
    }

    pub(in crate::personal_keys::gateway::images) fn bad_response(message: &str) -> Self {
        Self {
            status: 502,
            body: json!({"type":"upstream_error","message":message}),
            empty: false,
        }
    }

    pub(in crate::personal_keys::gateway::images) fn read_error(
        error: Option<&reqwest::Error>,
    ) -> Self {
        let failure = crate::personal_keys::gateway::stream_read::Failure::read(error);
        let (code, message) = (failure.code(), failure.message());
        Self {
            status: 502,
            body: json!({"type":"upstream_error","code":code,"message":message}),
            empty: false,
        }
    }

    pub(in crate::personal_keys::gateway::images) fn truncated() -> Self {
        Self {
            status: 502,
            body: crate::personal_keys::gateway::stream_read::Failure::Truncated.body(),
            empty: false,
        }
    }

    pub(in crate::personal_keys::gateway::images) fn native_error(doc: &Value) -> Option<Self> {
        Self::event(doc).or_else(|| {
            let err = doc.get("error").filter(|v| !v.is_null())?;
            Self::event(&json!({"type":"error","error":err}))
        })
    }

    pub(super) fn refusal(text: String) -> Self {
        Self {
            status: 400,
            body: json!({"type":"image_generation_user_error","code":"content_policy_violation","message":text}),
            empty: false,
        }
    }

    pub(in crate::personal_keys::gateway::images) fn event(doc: &Value) -> Option<Self> {
        let err = match doc["type"].as_str()? {
            "response.failed" => &doc["response"]["error"],
            "error" if doc.get("code").is_some() || !doc["error"].is_object() => doc,
            "error" => &doc["error"],
            "response.incomplete" => {
                let reason = doc["response"]["incomplete_details"]["reason"]
                    .as_str()
                    .unwrap_or("");
                let policy = reason.eq_ignore_ascii_case("content_filter");
                let message = if reason.trim().is_empty() {
                    "Upstream did not complete image generation".to_owned()
                } else {
                    format!("Upstream image generation incomplete: {reason}")
                };
                return Some(Self {
                    status: if policy { 400 } else { 502 },
                    body: json!({"type":if policy {"image_generation_user_error"} else {"upstream_error"}, "code":"response_incomplete","message":message}),
                    empty: false,
                });
            }
            _ => return None,
        };
        let kind = err["type"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let code = err["code"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let status = if kind.contains("rate_limit") || code.contains("rate_limit") {
            429
        } else if kind.contains("authentication")
            || code.contains("invalid_api_key")
            || code == "unauthorized"
        {
            401
        } else if kind.contains("permission") || code == "forbidden" {
            403
        } else if kind.contains("not_found") || code.contains("not_found") {
            404
        } else if kind.contains("invalid_request")
            || kind == "image_generation_user_error"
            || code == "moderation_blocked"
            || ["content_policy", "policy_violation", "safety_violation"]
                .iter()
                .any(|k| code.contains(k))
        {
            400
        } else {
            502
        };
        let mut body = json!({});
        for k in ["type", "message", "param", "code"] {
            if let Some(s) = err[k].as_str() {
                body[k] = s.into();
            }
        }
        Some(Self {
            status,
            body,
            empty: false,
        })
    }

    pub(in crate::personal_keys::gateway::images) fn capability_http(
        status: u16,
        raw: &[u8],
    ) -> Option<Self> {
        let doc: Value = serde_json::from_slice(raw).ok()?;
        for obj in [&doc["error"], &doc["response"]["error"], &doc] {
            if obj["code"].as_str().is_some_and(|s| {
                s.trim()
                    .eq_ignore_ascii_case("image_generation_unavailable")
            }) {
                let mut failure = Self::event(&json!({"type":"error","error":obj}))?;
                failure.status = status;
                return Some(failure);
            }
        }
        None
    }

    pub(in crate::personal_keys::gateway::images) async fn rejection(
        self,
        gateway: &super::super::Gateway,
        account: &Account,
        key: &str,
        headers: &axum::http::HeaderMap,
        before_output: bool,
        report_failure_outcome: bool,
    ) -> Rejection {
        let store = &gateway.store;
        let unavailable = self.body["code"].as_str().is_some_and(|s| {
            s.trim()
                .eq_ignore_ascii_case("image_generation_unavailable")
        });
        if unavailable
            && crate::accounts::openai_health::cool_image_tool(store, account)
                .await
                .is_err()
        {
            store.log_warning(
                "service.openai_gateway",
                "openai_images.oauth_cooldown_write_failed",
            );
        }
        let message = self.body["message"].as_str().unwrap_or("");
        let driver_rejected = crate::image_request::codex::driver_rejected(
            self.status,
            message,
            &crate::image_request::codex::main_model(),
        );
        let capacity = super::super::capacity(&self.body);
        use crate::personal_keys::gateway::recovery::{self, Reason};
        let doc = json!({"error":self.body});
        let mut advice = recovery::read(self.status, &doc, capacity, headers);
        if unavailable {
            advice.reason = Reason::Ineligible;
        }
        let retryable = before_output
            && !driver_rejected
            && (capacity
                || advice.reason == Reason::Ineligible
                || self.server_error()
                || self.status == 429);
        if capacity {
            gateway.openai.ws.transient.capacity_failure(&account.id);
        }
        if report_failure_outcome && !capacity {
            gateway.openai
                .ws
                .transient
                .report(store, &account.id, !retryable && !self.server_error(), None)
                .await;
        }
        let mut pool_retry = 0;
        if retryable && !unavailable && !self.empty && !capacity && advice.reason != Reason::Service
        {
            let raw = doc.to_string().to_ascii_lowercase();
            match crate::accounts::openai_health::observe(
                store,
                account,
                crate::accounts::openai_health::Rejection {
                    status: self.status,
                    headers,
                    raw: &raw,
                    json: &doc,
                    message,
                    capacity,
                },
            )
            .await
            {
                Ok(false) => {
                    pool_retry = account
                        .pool
                        .as_ref()
                        .and_then(|p| p.retries(self.status))
                        .unwrap_or(0)
                }
                Ok(true) => (),
                Err(_) => store.log_warning(
                    "service.openai_gateway",
                    "openai_images.health_write_failed",
                ),
            }
        }
        let mut public = json!({"type":"upstream_error","message":"Upstream request failed"});
        for field in ["type", "message", "code", "param"] {
            if let Some(s) = self.body[field]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.contains(key) && !account.echoes_credential(s))
            {
                public[field] = crate::accounts::sanitize_provider_message(s)
                    .chars()
                    .take(2048)
                    .collect::<String>()
                    .into();
            }
        }
        let mut error = Error::new(
            self.status,
            "upstream_error",
            public["message"].as_str().unwrap_or_default(),
        )
        .with_upstream_status(self.status);
        if let Some(p) = error.4.as_mut() {
            p.client_body = serde_json::to_vec(&json!({"error":public}))
                .ok()
                .map(Vec::into_boxed_slice);
        }
        error.6 = advice;
        Rejection {
            switch: retryable,
            same_account: if self.empty && retryable {
                account.pool.as_ref().map_or(3, |p| p.limit())
            } else {
                pool_retry
            },
            error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_request::codex::driver_rejected;

    #[test]
    fn image_capacity_signals_are_scoped_to_provider_error_fields() {
        use super::super::super::capacity;
        for error in [
            json!({"type":" SLOW_DOWN "}),
            json!({"code":"provider.server_overloaded.retry"}),
            json!({"message":"The servers are currently overloaded"}),
            json!({"code":"server_error","message":"Upstream service overloaded"}),
            json!({"type":"server_error","message":"Upstream service is temporarily overloaded"}),
        ] {
            assert!(capacity(&error));
            assert!(capacity(&json!({"response":{"error":error}})));
        }
        assert!(!capacity(
            &json!({"error":{"type":"server_error","message":"Internal error"}})
        ));
        assert!(!capacity(
            &json!({"error":{"message":"Upstream service overloaded"}})
        ));
        assert!(!capacity(&json!({"metadata":{"code":"slow_down"}})));
    }

    #[test]
    fn plan_rejection_requires_the_configured_driver_and_codex_400() {
        let message =
            "The 'synthetic-driver' model_is not supported when using CODEX with this account.";
        assert!(driver_rejected(400, message, "synthetic-driver"));
        assert!(!driver_rejected(403, message, "synthetic-driver"));
        assert!(!driver_rejected(400, message, "driver"));
        assert!(!driver_rejected(
            400,
            "'synthetic-driver' is overloaded",
            "synthetic-driver"
        ));
    }
    #[tokio::test]
    async fn reset_after_the_first_http2_data_frame_has_the_upstream_stream_code() {
        use axum::body::Bytes;
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (read, reset) = tokio::sync::oneshot::channel();
            let server = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let mut conn = h2::server::handshake(socket).await.unwrap();
                let (_, mut reply) = conn.accept().await.unwrap().unwrap();
                let mut body = reply
                    .send_response(axum::http::Response::new(()), false)
                    .unwrap();
                let handler = tokio::spawn(async move {
                    body.send_data(Bytes::from_static(b"preview"), false)
                        .unwrap();
                    if reset.await.is_ok() {
                        body.send_reset(h2::Reason::INTERNAL_ERROR);
                    }
                });
                while conn.accept().await.is_some() {}
                handler.await.unwrap();
            });
            let client = reqwest::Client::builder()
                .no_proxy()
                .http2_prior_knowledge()
                .build()
                .unwrap();
            let mut res = client
                .get(format!("http://{addr}/fixture"))
                .send()
                .await
                .unwrap();
            assert_eq!(res.version(), axum::http::Version::HTTP_2);
            assert_eq!(res.chunk().await.unwrap().unwrap().as_ref(), b"preview");
            read.send(()).unwrap();
            let err = res.chunk().await.unwrap_err();
            assert_eq!(
                Failure::read_error(Some(&err)).body["code"],
                "upstream_http2_stream_error"
            );
            drop(res);
            drop(client);
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn interrupted_body_has_a_safe_retry_code_distinct_from_size_and_eof() {
        use crate::personal_keys::gateway::count::response::{ReadFailure, read_bounded};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut conn, _) = listener.accept().await.unwrap();
            let mut req = [0; 1024];
            conn.read(&mut req).await.unwrap();
            conn.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nabc",
            )
            .await
            .unwrap();
        });
        let mut resp = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}/image"))
            .send()
            .await
            .unwrap();
        let Err(ReadFailure::Transport(err)) = read_bounded(&mut resp, 100).await else {
            panic!("expected truncated upstream body");
        };
        assert_eq!(
            Failure::read_error(Some(&err)).body["code"],
            "upstream_stream_read_error"
        );
        assert_eq!(
            Failure::truncated().body["code"],
            "upstream_stream_truncated"
        );
        let mut oversized = reqwest::Response::from(axum::http::Response::new("abc"));
        assert!(matches!(
            read_bounded(&mut oversized, 2).await,
            Err(ReadFailure::TooLarge)
        ));
        server.await.unwrap();
    }
}
