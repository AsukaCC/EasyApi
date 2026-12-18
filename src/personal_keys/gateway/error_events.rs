mod history;
use super::{Error, Tariff, messages, usage::Record};
use crate::Store;
use serde_json::Value;
use std::{borrow::Cow, net::IpAddr, time::Duration};

pub(super) struct Provider {
    status: Option<u16>,
    pub(super) diagnostic: Option<String>,
    pub(super) sample: Option<zeroize::Zeroizing<String>>,
    kind: Option<&'static str>,
    trace: Option<String>,
    code: Option<&'static str>,
    // Returned only to the requesting client. The history writer uses status and kind.
    pub(super) client_body: Option<Box<[u8]>>,
    pub(super) skip_monitoring: bool,
    retry_before_output: bool,
    pool_retries: Option<u8>,
}
impl Provider {
    fn message_for_monitor(
        route: &crate::accounts::dispatch::Route,
        raw: &[u8],
    ) -> Option<zeroize::Zeroizing<String>> {
        let message = super::count::response::upstream_message(raw)?;
        route
            .can_return_error_body(message.as_bytes())
            .then(|| zeroize::Zeroizing::new(message.chars().take(600).collect()))
    }

    pub(super) async fn read_body(
        response: &mut reqwest::Response,
        limit: usize,
        deadline: Duration,
    ) -> (Vec<u8>, bool) {
        let mut raw = Vec::new();
        let complete = tokio::time::timeout(deadline, async {
            loop {
                match response.chunk().await {
                    Ok(Some(bytes)) => {
                        let n = bytes.len().min(limit - raw.len());
                        raw.extend_from_slice(&bytes[..n]);
                        if n < bytes.len() {
                            return false;
                        }
                    }
                    Ok(None) => return true,
                    Err(_) => return false,
                }
            }
        })
        .await
        .unwrap_or(false);
        (raw, complete)
    }

    pub async fn observe(
        store: &Store,
        route: &crate::accounts::dispatch::Route,
        response: &mut reqwest::Response,
        status: u16,
        buffered: Option<(Vec<u8>, bool)>,
    ) -> super::Result<Error> {
        if let Some(model) = &route.antigravity_model {
            let (body, complete) = match buffered {
                Some(body) => body,
                None => Self::read_body(response, 512 * 1024, Duration::from_secs(30)).await,
            };
            let rule = route
                .apply_messages_error_rule(store, status, &body)
                .await
                .map_err(|_| Error::storage())?;
            if !rule && status == 429 && route.handles_error(status) {
                crate::accounts::dispatch::gemini::messages_rate_limit(store, route, model, &body)
                    .await
                    .map_err(|_| Error::storage())?;
            }
            if route.oauth_messages.is_some() {
                let (code, kind, message) = match status {
                    400 => (400, "invalid_request_error", "Invalid request"),
                    401 => (
                        502,
                        "authentication_error",
                        "Upstream authentication failed",
                    ),
                    403 => (502, "permission_error", "Upstream access forbidden"),
                    429 => (429, "rate_limit_error", "Upstream rate limit exceeded"),
                    529 => (503, "overloaded_error", "Upstream service overloaded"),
                    _ => (502, "upstream_error", "Upstream request failed"),
                };
                return Ok(Error::new(code, kind, message).with_upstream_status(status));
            }
            let mut error = Error::new(status, "upstream_error", "Upstream request failed")
                .with_upstream_status(status);
            if complete && let Some(provider) = error.4.as_mut() {
                provider.kind = crate::public_provider_error_type(&body);
                provider.sample = Self::message_for_monitor(route, &body);
                if route.can_return_error_body(&body)
                    && serde_json::from_slice::<Value>(&body).is_ok()
                {
                    provider.client_body = Some(body.into_boxed_slice());
                }
            }
            return Ok(error);
        }
        let needs_body = crate::accounts::cooldown::needs_body(route, status, response.headers());
        if !needs_body {
            // Header-only blocks must take effect even if the provider stalls sending its body.
            crate::accounts::cooldown::observe(store, route, status, response.headers(), &[])
                .await
                .map_err(|_| Error::storage())?;
        }
        let diagnostics_limit = if needs_body { 64 * 1024 } else { 8192 };
        let rules = crate::settings::error_rules::active(store).await?;
        let (limit, deadline) = if status == 400 || !rules.is_empty() {
            (512 * 1024, Duration::from_secs(30))
        } else {
            (diagnostics_limit, Duration::from_millis(250))
        };
        let (raw, complete) = match buffered {
            Some(body) => body,
            None => Self::read_body(response, limit, deadline).await,
        };
        if needs_body {
            crate::accounts::cooldown::observe(
                store,
                route,
                status,
                response.headers(),
                &raw[..raw.len().min(diagnostics_limit)],
            )
            .await
            .map_err(|_| Error::storage())?;
        }
        let kind = if complete {
            crate::public_provider_error_type(&raw)
        } else {
            None
        };
        let rule = crate::settings::error_rules::matched(&rules, "anthropic", status, &raw);
        let compatibility = status == 400
            && !route.passthrough
            && store.8.failover_on_400
            && route.handles_error(status)
            && complete
            && super::count::response::compatibility_rejection(&raw);
        let retry = matches!(status, 401 | 403 | 429 | 500..) || compatibility;
        // The exhausted-failover mapper has no special case for a compatible 400.
        let mut error = if compatibility {
            Error::new(502, "upstream_error", "Upstream request failed")
        } else {
            messages::provider_error(status)
        };
        if (400..500).contains(&status)
            && !matches!(status, 401 | 403 | 429)
            && !route.handles_error(status)
        {
            error = Error::new(
                502,
                "upstream_error",
                "Upstream request failed after retries",
            );
        }
        if let Some(rule) = rule {
            error = Self::rule_response(rule, route, status, &raw, complete);
        }
        error.4 = Some(Box::new(Self {
            diagnostic: None,
            trace: None,
            status: Some(status),
            sample: if complete {
                Self::message_for_monitor(route, &raw)
            } else {
                None
            },
            kind,
            code: None,
            pool_retries: if retry && !compatibility {
                route.pool.as_ref().and_then(|p| p.retries(status))
            } else {
                None
            },
            retry_before_output: retry,
            skip_monitoring: rule.is_some_and(|r| r.skip_monitoring),
            client_body: (rule.is_none()
                && !retry
                && status == 400
                && route.handles_error(status)
                && complete
                && route.can_return_error_body(&raw))
            .then(|| raw.into_boxed_slice()),
        }));
        Ok(error)
    }

    fn rule_response(
        rule: &crate::settings::error_rules::Config,
        route: &crate::accounts::dispatch::Route,
        status: u16,
        raw: &[u8],
        complete: bool,
    ) -> Error {
        let code = if rule.passthrough_code {
            status
        } else {
            rule.response_code
                .and_then(|n| u16::try_from(n).ok())
                .filter(|n| (100..=999).contains(n))
                .unwrap_or(502)
        };
        let message = if rule.passthrough_body && complete {
            super::count::response::upstream_message(raw).unwrap_or_default()
        } else if rule.passthrough_body {
            "Upstream request failed".to_owned()
        } else {
            rule.custom_message.clone().unwrap_or_default()
        };
        let message = if route.can_return_error_body(message.as_bytes()) {
            &message
        } else {
            "Upstream request failed"
        };
        Error::new(code, "upstream_error", message)
    }

    pub(super) async fn stream_error(
        store: &Store,
        route: &crate::accounts::dispatch::Route,
        headers: &reqwest::header::HeaderMap,
        started: bool,
        raw: &[u8],
    ) -> super::Result<Error> {
        // The fixed gateway treats only a pre-output overload as 529. All other
        // named error frames use semantic 403, without 403 account side effects.
        let overloaded = !started
            && serde_json::from_slice::<Value>(raw)
                .is_ok_and(|v| v["error"]["type"] == "overloaded_error");
        let status = if overloaded { 529 } else { 403 };
        if route.antigravity_model.is_some() {
            return Ok(
                Error::new(status, "upstream_error", "Upstream stream failed")
                    .with_upstream_status(status),
            );
        }
        if overloaded {
            crate::accounts::cooldown::observe(store, route, status, headers, raw)
                .await
                .map_err(|_| Error::storage())?;
        }
        let rules = crate::settings::error_rules::active(store).await?;
        let rule = crate::settings::error_rules::matched(&rules, "anthropic", status, raw);
        let mut e = rule.map_or_else(
            || messages::provider_error(status),
            |r| Self::rule_response(r, route, status, raw, true),
        );
        e.4 = Some(Box::new(Self {
            diagnostic: None,
            trace: None,
            status: Some(status),
            sample: Self::message_for_monitor(route, raw),
            kind: None,
            code: None,
            client_body: None,
            pool_retries: None,
            retry_before_output: !started,
            skip_monitoring: rule.is_some_and(|r| r.skip_monitoring),
        }));
        Ok(e)
    }

    // WS error codes describe a turn, not an HTTP response to the upgrade.
    pub(super) fn ws_error(frame: &Value, error: &Value) -> Error {
        let status = [&error["status_code"], &error["status"], &frame["status"]]
            .into_iter()
            .filter_map(Value::as_u64)
            .find(|n| (400..=599).contains(n))
            .map(|n| n as u16);
        let codes = [
            error["code"].as_str().unwrap_or(""),
            error["type"].as_str().unwrap_or(""),
        ];
        let (fallback, kind) = codes
            .into_iter()
            .find_map(|s| match s.trim().to_ascii_lowercase().as_str() {
                "invalid_request_error"
                | "bad_request"
                | "invalid_encrypted_content"
                | "previous_response_not_found" => Some((400, "invalid_request_error")),
                "authentication_error" | "invalid_api_key" | "unauthorized" => {
                    Some((401, "authentication_error"))
                }
                "permission_error" | "forbidden" => Some((403, "permission_error")),
                "rate_limit_error"
                | "rate_limit_exceeded"
                | "insufficient_quota"
                | "usage_limit_reached" => Some((429, "rate_limit_error")),
                "server_error" | "internal_error" | "api_error" => Some((502, "api_error")),
                "server_is_overloaded" | "slow_down" | "overloaded_error" => {
                    Some((503, "overloaded_error"))
                }
                _ => None,
            })
            .map_or((502, None), |(s, k)| (s, Some(k)));
        let code = error["code"].as_str().and_then(|value| {
            [
                "invalid_request_error",
                "bad_request",
                "invalid_encrypted_content",
                "previous_response_not_found",
                "invalid_api_key",
                "unauthorized",
                "forbidden",
                "rate_limit_exceeded",
                "insufficient_quota",
                "usage_limit_reached",
                "server_error",
                "internal_error",
                "server_is_overloaded",
                "slow_down",
            ]
            .into_iter()
            .find(|s| s.eq_ignore_ascii_case(value.trim()))
        });
        let mut e = Error::new(
            status.unwrap_or(fallback),
            "upstream_error",
            "Upstream request failed",
        );
        e.4 = Some(Box::new(Self {
            diagnostic: None,
            trace: None,
            sample: None,
            status,
            kind,
            code,
            client_body: None,
            pool_retries: None,
            retry_before_output: false,
            skip_monitoring: false,
        }));
        e
    }
    pub(super) fn public_error(&self) -> Value {
        serde_json::json!({"type":self.kind.unwrap_or("upstream_error"),"code":self.code.or(self.kind).unwrap_or("upstream_error"),"message":"Upstream request failed"})
    }
}

impl Error {
    pub(super) fn with_upstream_status(mut self, status: u16) -> Self {
        self.4 = Some(Box::new(Provider {
            diagnostic: None,
            trace: None,
            sample: None,
            status: Some(status),
            kind: None,
            code: None,
            client_body: None,
            pool_retries: None,
            retry_before_output: false,
            skip_monitoring: false,
        }));
        self
    }
    pub(super) fn with_stream_failure(mut self, message: &str, trace: Option<&str>) -> Self {
        if self.4.is_none() {
            self = self.with_upstream_status(502);
        }
        if let Some(provider) = self.4.as_mut() {
            provider.kind = Some("upstream_error");
            provider.code = Some(self.1);
            provider.diagnostic = Some(message.to_owned());
            provider.trace = trace.map(str::to_owned);
        }
        self
    }
    pub(super) fn pool_retries(&self) -> Option<u8> {
        self.4.as_ref().and_then(|p| p.pool_retries)
    }
    pub(super) fn empty_antigravity_stream() -> Self {
        let mut error = Self::new(502, "upstream_error", "Empty stream response from upstream")
            .with_upstream_status(502);
        if let Some(provider) = error.4.as_mut() {
            provider.retry_before_output = true;
            provider.pool_retries = Some(3);
        }
        error
    }
    pub(super) fn search_proxy_failure() -> Self {
        Self::new(502, "upstream_error", "Search account proxy unavailable")
            .with_upstream_status(502)
            .retryable_rejection()
    }
    pub(super) fn retryable_rejection(mut self) -> Self {
        if let Some(provider) = &mut self.4 {
            provider.retry_before_output = true;
        }
        self
    }
    pub(super) fn retry_before_output(&self) -> bool {
        self.4.as_ref().is_some_and(|p| p.retry_before_output)
    }
    pub(super) fn upstream_status(&self) -> Option<u16> {
        self.4.as_ref().and_then(|p| p.status)
    }
    pub(super) fn after_retry(self, last: Option<u16>) -> Self {
        if self.0 < 400
            && self.4.is_none()
            && let Some(status) = last
        {
            return self.with_upstream_status(status);
        }
        self
    }
    // Use the original error before replacing the message for user-visible history.
    fn ops_business_limited(&self) -> bool {
        if matches!(
            self.1,
            "INSUFFICIENT_BALANCE"
                | "USAGE_LIMIT_EXCEEDED"
                | "SUBSCRIPTION_NOT_FOUND"
                | "SUBSCRIPTION_INVALID"
                | "API_KEY_QUOTA_EXHAUSTED"
                | "API_KEY_EXPIRED"
                | "api_key_in_query_deprecated"
                | "gateway_queue_full"
                | "gateway_concurrency_limit"
                | "INVALID_API_KEY"
                | "API_KEY_REQUIRED"
                | "API_KEY_DISABLED"
                | "USER_NOT_FOUND"
                | "USER_INACTIVE"
                | "GROUP_DELETED"
                | "GROUP_DISABLED"
                | "ACCESS_DENIED"
        ) {
            return true;
        }
        let msg = self.2.to_lowercase();
        [
            "no active subscription found for this group",
            "subscription is invalid or expired",
            "insufficient balance",
            "insufficient account balance",
            "api key 额度已用完",
            "api key 5小时限额已用完",
            "api key 日限额已用完",
            "api key 7天限额已用完",
            "daily usage limit exceeded",
            "weekly usage limit exceeded",
            "monthly usage limit exceeded",
            "usage quota exhausted for this platform",
            "requests-per-minute limit exceeded",
            "too many pending requests",
            "concurrency limit exceeded",
            "concurrency limit reached",
            "this group is restricted to claude code clients",
            "this group does not allow /v1/messages dispatch",
            "image generation is not enabled for this group",
            "token counting is not supported for this platform",
            "typesafe models are only available through post /v1/systemone",
            "images api is not supported for this platform",
            "this account only allows codex official clients",
            "openai wsv1 is temporarily unsupported",
        ]
        .iter()
        .any(|part| msg.contains(part))
            || (msg.contains("reasoning effort") && msg.contains("exceeds this group's limit"))
            || (msg.contains("model ") && msg.contains(" not in whitelist"))
            || (msg.contains("beta feature ") && msg.contains(" is not allowed"))
            || (msg.contains("openai service_tier=") && msg.contains(" is not allowed for model"))
    }
    fn ops_routing_capacity(&self) -> bool {
        if self.1 != "api_error" || self.4.is_some() {
            return false;
        }
        let message = self.2.to_ascii_lowercase();
        [
            "no available account",
            "no available openai accounts",
            "no available compatible accounts",
        ]
        .iter()
        .any(|text| message.contains(text))
    }
    fn excluded_from_history(&self) -> bool {
        self.4.as_ref().is_some_and(|p| p.skip_monitoring)
            || matches!(
                self.1,
                "INVALID_API_KEY"
                    | "API_KEY_REQUIRED"
                    | "API_KEY_DISABLED"
                    | "ACCESS_DENIED"
                    | "USER_INACTIVE"
                    | "GROUP_DELETED"
                    | "GROUP_DISABLED"
                    | "GROUP_NOT_ALLOWED"
            )
            || (self.1 == "permission_error" && self.2 == super::usage::UNASSIGNED_GROUP)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Endpoint {
    Messages,
    CountTokens,
    Responses,
    ChatHttp,
    AlphaSearch,
    Embeddings,
    Media(&'static str),
    ResponsesHttp,
    CompactHttp,
}

struct Event<'a> {
    upstream_detail: Option<&'a str>,
    business_limited: bool,
    routing_capacity: bool,
    sample: &'a str,
    diagnostic: &'a str,
    phase: &'a str,
    kind: &'a str,
    message: &'a str,
    status: u16,
    upstream_status: Option<u16>,
    body: &'a str,
}

#[derive(Clone)]
pub(super) struct Attempt {
    monitor_request: uuid::Uuid,
    access: crate::settings::ops::system_logs::access::Context,
    pub(super) key_prefix: Option<String>,
    switches: std::sync::Arc<std::sync::atomic::AtomicU32>,
    history: std::sync::Arc<history::History>,
    upstream_failures: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub(super) http_platform: Option<String>,
    owner: String,
    key: String,
    group: Option<String>,
    peer: Option<IpAddr>,
    model: Option<String>,
    stream: Option<bool>,
    endpoint: Endpoint,
}
impl Attempt {
    pub(super) fn transport_failure(&self, account: &crate::accounts::openai_ws::Account) {
        let message = if matches!(self.endpoint, Endpoint::Media(path) if path.starts_with("/v1/custom-voices") || matches!(path,"/tts"|"/v1/tts"|"/stt"|"/v1/stt"))
        {
            "Upstream voice request failed"
        } else if matches!(self.endpoint, Endpoint::Embeddings | Endpoint::AlphaSearch) {
            "Upstream request failed"
        } else {
            "Upstream image request failed"
        };
        self.history.transport_failure(account, message);
        self.upstream_failures
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    pub(super) fn observe_switch(&self) {
        self.history.switched();
        self.switches
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    pub(super) fn observe_rejection(
        &self,
        error: &Error,
        account: &str,
        platform: &str,
        proxy: Option<&crate::proxies::ForwardProxy>,
        passthrough: bool,
        trace: Option<&str>,
    ) {
        self.history
            .push(error, account, platform, proxy, passthrough, trace);
        if error.upstream_status().is_some() {
            self.upstream_failures
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn new(row: &Record, peer: Option<IpAddr>, endpoint: Endpoint) -> Self {
        Self {
            monitor_request: uuid::Uuid::now_v7(),
            access: crate::settings::ops::system_logs::access::Context::current(),
            key_prefix: None,
            switches: Default::default(),
            history: Default::default(),
            upstream_failures: Default::default(),
            http_platform: (matches!(
                endpoint,
                Endpoint::AlphaSearch
                    | Endpoint::Embeddings
                    | Endpoint::ChatHttp
                    | Endpoint::ResponsesHttp
                    | Endpoint::Media(_)
            ) || endpoint == Endpoint::Messages
                && row
                    .group_platform
                    .as_deref()
                    .is_some_and(super::responses_ws::http::provider_messages::provider))
            .then(|| row.group_platform.clone())
            .flatten(),
            owner: row.user_id.clone(),
            key: row.id.clone(),
            group: row.group_id.clone(),
            peer,
            model: None,
            stream: None,
            endpoint,
        }
    }
    pub fn responses(row: &Record, peer: Option<IpAddr>, model: &str) -> Self {
        let mut a = Self::new(row, peer, Endpoint::Responses);
        a.stream = Some(true);
        a.model = Tariff::responses(model).is_some().then(|| model.into());
        a
    }
    pub fn identify(&mut self, model: &str, stream: bool) {
        // Arbitrary strings in the model field are not safe telemetry. Keep only the known billable model names.
        self.model = (if matches!(self.endpoint, Endpoint::Media(_)) {
            crate::ops_log_redact::is_public_model(model)
        } else if matches!(
            self.endpoint,
            Endpoint::ResponsesHttp
                | Endpoint::CompactHttp
                | Endpoint::ChatHttp
                | Endpoint::AlphaSearch
                | Endpoint::Embeddings
        ) {
            Tariff::responses(model).is_some()
        } else if self.endpoint == Endpoint::CountTokens && self.http_platform.is_some() {
            crate::accounts::default_model_rows(self.http_platform.as_deref().unwrap_or_default())
                .iter()
                .any(|row| row["id"] == model)
        } else {
            messages::priced_v1(model)
        })
        .then(|| model.into());
        self.stream = Some(stream);
    }
    pub async fn failed(&self, store: &Store, e: &Error) {
        if store.8.ops.enabled == Some(false) || e.excluded_from_history() {
            return;
        }
        if self.endpoint == Endpoint::Messages
            && e.0 < 400
            && let Some(status) = e.upstream_status()
        {
            // Upstream context takes precedence over the in-band fallback marker.
            self.recovered(store, e.0, status).await;
            return;
        }
        if self.record(store, e).await.is_err() {
            store.log_error("gateway.errors", "Failed to record gateway error event");
        }
    }

    async fn record(&self, store: &Store, e: &Error) -> Result<(), sqlx::Error> {
        use crate::settings::ops::records_error;
        let count_tokens = self.endpoint == Endpoint::CountTokens;
        let client_body: Cow<'_, [u8]> = match self.endpoint {
            Endpoint::CompactHttp
            | Endpoint::ResponsesHttp
            | Endpoint::AlphaSearch
            | Endpoint::Embeddings
            | Endpoint::ChatHttp
            | Endpoint::Media(_) => Cow::Owned(e.responses_body().to_string().into_bytes()),
            Endpoint::Responses => Cow::Owned(e.websocket_error().to_string().into_bytes()),
            _ => match e.4.as_ref().and_then(|p| p.client_body.as_deref()) {
                Some(raw) => Cow::Borrowed(raw),
                None => Cow::Owned(e.http_body().to_string().into_bytes()),
            },
        };
        // Most count requests need no diagnostics writer. A settings change that
        // commits before the insert must also take effect for an in-flight request.
        if count_tokens {
            let mut tx = store.0.begin().await?;
            if !records_error(&mut tx, true, &client_body).await? {
                return Ok(());
            }
            tx.commit().await?;
        }
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if !records_error(&mut tx, count_tokens, &client_body).await? {
            return Ok(());
        }
        let (phase, kind, msg) = match e.1 {
            "invalid_request_error" => ("request", "invalid_request_error", "Invalid request"),
            "billing_error"
            | "INSUFFICIENT_BALANCE"
            | "USAGE_LIMIT_EXCEEDED"
            | "API_KEY_QUOTA_EXHAUSTED" => {
                ("request", "billing_error", "Insufficient balance or quota")
            }
            "gateway_queue_full" | "gateway_concurrency_limit" | "rate_limit_exceeded" => {
                ("request", "rate_limit_error", "Rate limit exceeded")
            }
            "api_error" | "model_not_found" | "billing_service_error" => {
                ("routing", e.1, "Service unavailable for this request")
            }
            code if super::stream_read::Failure::is_code(code) => {
                ("upstream", "upstream_error", e.2.as_str())
            }
            "server_error" | "upstream_error" | "not_found_error" | "overloaded_error"
            | "rate_limit_error" => (
                "upstream",
                e.4.as_ref().and_then(|p| p.kind).unwrap_or(e.1),
                "Upstream request failed",
            ),
            "INTERNAL_ERROR" => ("internal", "api_error", "Internal service error"),
            _ => ("auth", e.1, "Request not authorized"),
        };
        let body =
            e.4.as_ref()
                .and_then(|p| p.kind)
                .map(|k| serde_json::json!({"error":{"type":k}}).to_string())
                .unwrap_or_default();
        self.insert(
            store,
            &mut tx,
            Event {
                upstream_detail: e.4.as_ref().and_then(|p| p.diagnostic.as_deref()),
                business_limited: e.ops_business_limited(),
                routing_capacity: e.ops_routing_capacity(),
                sample: e
                    .4
                    .as_ref()
                    .and_then(|p| p.sample.as_ref())
                    .map(|s| s.as_str())
                    .unwrap_or(&e.2),
                diagnostic: &e.2,
                phase,
                kind,
                message: msg,
                status: e.0,
                upstream_status: e.upstream_status(),
                body: &body,
            },
        )
        .await?;
        tx.commit().await
    }

    pub async fn recovered(&self, store: &Store, status: u16, upstream_status: u16) {
        if store.8.ops.enabled == Some(false) {
            return;
        }
        let result = async {
            let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
            // A successful retry has no client error body to match. The fixed gateway
            // records the last upstream failure once, under the actual success status.
            if crate::settings::ops::monitoring(&mut tx).await? {
                self.insert(
                    store,
                    &mut tx,
                    Event {
                        upstream_detail: None,
                        business_limited: false,
                        routing_capacity: false,
                        sample: "",
                        diagnostic: "",
                        phase: "upstream",
                        kind: "upstream_error",
                        message: &format!("Recovered upstream error {upstream_status}"),
                        status,
                        upstream_status: Some(upstream_status),
                        body: "",
                    },
                )
                .await?;
            }
            tx.commit().await
        }
        .await;
        if result.is_err() {
            store.log_error(
                "gateway.errors",
                "Failed to record recovered upstream error",
            );
        }
    }

    async fn insert(
        &self,
        store: &Store,
        db: &mut sqlx::SqliteConnection,
        event: Event<'_>,
    ) -> Result<(), sqlx::Error> {
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        // Diagnostics failure must not turn a completed upstream interaction into a retry or a second charge.
        let (endpoint, platform, request_type) = match self.endpoint {
            Endpoint::Media(path) => (
                path,
                self.http_platform.as_deref().unwrap_or("openai"),
                self.stream.map(|s| if s { 2 } else { 1 }),
            ),
            Endpoint::Responses => ("/v1/responses", "openai", Some(3)),
            Endpoint::ResponsesHttp
            | Endpoint::CompactHttp
            | Endpoint::ChatHttp
            | Endpoint::AlphaSearch
            | Endpoint::Embeddings => (
                if self.endpoint == Endpoint::AlphaSearch {
                    "/v1/alpha/search"
                } else if self.endpoint == Endpoint::Embeddings {
                    "/v1/embeddings"
                } else if self.endpoint == Endpoint::ChatHttp {
                    "/v1/chat/completions"
                } else if self.endpoint == Endpoint::CompactHttp {
                    "/v1/responses/compact"
                } else {
                    "/v1/responses"
                },
                self.http_platform.as_deref().unwrap_or("openai"),
                self.stream.map(|s| if s { 2 } else { 1 }),
            ),
            path => (
                if path == Endpoint::CountTokens {
                    "/v1/messages/count_tokens"
                } else {
                    "/v1/messages"
                },
                self.http_platform.as_deref().unwrap_or("anthropic"),
                self.stream.map(|s| if s { 2 } else { 1 }),
            ),
        };
        let attempts = self
            .upstream_failures
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(u32::from(event.upstream_status.is_some()));
        // Only derived categories, a bounded masked sample and its keyed grouping tag
        // enter SQLite. The user history keeps its existing message projection.
        let (category, detail_category, sample, tag) = if self.endpoint != Endpoint::CountTokens
            && (event.status >= 400 || event.kind == "cyber_policy")
        {
            let message = if event.sample.is_empty() {
                event.message
            } else {
                event.sample
            };
            let excerpt = zeroize::Zeroizing::new(message.chars().take(600).collect::<String>());
            let select=format!("SELECT (SELECT {full} FROM (SELECT ?1 error_type,?2 error_owner,?3 status_code,
                    ?4 upstream_status_code,lower(?1||' '||?5||' '||?6||' '||?7) diagnostic)),
                (SELECT {detail} FROM (SELECT lower(trim(?1)) error_type,?2 error_owner,?3 status_code,?4 upstream_status_code,
                    lower(?1||' '||?7) diagnostic))",full=crate::channel_monitor::aggregate::CATEGORY,detail=*crate::channel_monitor::sample::SQLITE_CLASSIFIER);
            let owner = match event.phase {
                "upstream" => "provider",
                "internal" => "system",
                _ => "",
            };
            let (category, detail): (String, String) = sqlx::query_as(&select)
                .bind(event.kind)
                .bind(owner)
                .bind(i64::from(event.status))
                .bind(event.upstream_status.map(i64::from))
                .bind(event.diagnostic)
                .bind(event.body)
                .bind(excerpt.as_str())
                .fetch_one(&mut *db)
                .await?;
            let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &store.1.key_index);
            let mut mac = ring::hmac::Context::with_key(&key);
            mac.update(b"EasyApi/monitor-error-sample/v1\0");
            mac.update(event.phase.as_bytes());
            mac.update(&[0]);
            mac.update(excerpt.as_bytes());
            (
                Some(category),
                Some(detail),
                Some(crate::channel_monitor::sample::monitor_sample(&excerpt)),
                Some(hex::encode(mac.sign().as_ref())),
            )
        } else {
            (None, None, None, None)
        };
        let mut context = self.access.error_fields();
        if let Some(detail) = event.upstream_detail {
            context["upstream_error_detail"] = serde_json::json!(detail);
        }
        if let Some(events) = self.history.snapshot() {
            context["upstream_errors"] = serde_json::json!(events);
        }
        if let Some(prefix) = &self.key_prefix {
            context["api_key_prefix"] = serde_json::json!(prefix);
        }
        if event.upstream_status.is_some() && !event.sample.is_empty() {
            context["upstream_error_message"] =
                serde_json::json!(crate::monitor_sample(event.sample));
        }
        sqlx::query("INSERT INTO user_error_events(
                id,user_id,key_id,group_id,created_us,phase,kind,status_code,upstream_status_code,
                model,endpoint,platform,message,error_body,stream,request_type,client_ip,is_count_tokens,
                monitor_request,monitor_category,monitor_attempts,monitor_sample,monitor_sample_category,monitor_sample_tag,
                ops_business_limited,ops_provider,ops_switches,ops_context
            ) SELECT ?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?
            WHERE EXISTS(SELECT 1 FROM installation i WHERE i.singleton=1 AND (i.native_dispatch OR
                EXISTS(SELECT 1 FROM legacy_error_manifest JOIN legacy_usage_manifest USING(singleton,source_id) WHERE singleton=i.singleton)))")
            .bind(uuid::Uuid::now_v7().to_string())
            .bind(&self.owner).bind(&self.key).bind(&self.group)
            .bind(now).bind(event.phase).bind(event.kind).bind(i64::from(event.status))
            .bind(event.upstream_status.map(i64::from))
            .bind(self.model.as_deref().unwrap_or("")).bind(endpoint).bind(platform)
            .bind(event.message).bind(event.body).bind(self.stream.unwrap_or(false))
            .bind(request_type).bind(self.peer.map(|ip|ip.to_string())).bind(self.endpoint == Endpoint::CountTokens)
            .bind(self.monitor_request.to_string()).bind(category).bind(i64::from(attempts)).bind(sample).bind(detail_category).bind(tag)
            .bind(event.routing_capacity || attempts == 0 && event.business_limited)
            .bind(!event.routing_capacity && (attempts > 0 || event.phase == "upstream")).bind(i64::from(self.switches.load(std::sync::atomic::Ordering::Relaxed)))
            .bind(context.to_string()).execute(db).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_an_observed_status_is_a_provider_status() {
        for (frame, err, client, upstream, code) in [
            (
                json!({}),
                json!({"code":"rate_limit_exceeded"}),
                429,
                None,
                "rate_limit_exceeded",
            ),
            (
                json!({"status":401}),
                json!({"code":"invalid_api_key"}),
                401,
                Some(401),
                "invalid_api_key",
            ),
            (
                json!({"status":200}),
                json!({"message":"fixture-private","code":"fixture-private"}),
                502,
                None,
                "upstream_error",
            ),
            (
                json!({}),
                json!({"status_code":529,"type":"server_error","code":"fixture-private"}),
                529,
                Some(529),
                "api_error",
            ),
        ] {
            let e = Provider::ws_error(&frame, &err);
            let p = e.4.unwrap();
            assert_eq!((e.0, p.status), (client, upstream));
            let body = p.public_error();
            assert_eq!(body["code"], code);
            assert!(!body.to_string().contains("fixture-private"));
        }
    }
}
