//! One native Gemini attempt on a selected account. Successful stream responses
//! retain the upstream body and the credential context used to check public frames.
use super::{Account, Action};
use crate::{
    Store,
    accounts::{
        dispatch::passthrough,
        dto,
        gemini_request::{self, Wire},
        models, probe_account,
    },
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use serde_json::{Value, json};
use std::time::Duration;

pub(crate) struct Live {
    pub response: reqwest::Response,
    url: reqwest::Url,
    headers: HeaderMap,
    pub oauth: bool,
}

impl Live {
    pub fn echoes(&self, account: &Account, value: &str) -> bool {
        probe_account::echoes_secret(
            &account.fields.credentials,
            Some(&self.url),
            account.proxy.as_ref(),
            &self.headers,
            value,
        )
    }
}

pub(crate) struct Reply {
    pub live: Option<Live>,
    pub first_ms: Option<i64>,
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    pub request_id: Option<String>,
    pub insufficient_scope: bool,
    pub clear_binding: bool,
    pub switch_account: bool,
    pub same_account_retries: Option<u8>,
    pub hide_error: bool,
    pub usage: Option<Usage>,
}

pub(crate) enum Failure {
    Build(&'static str),
    Cancelled,
    CreditUnavailable,
    Connect,
    Transport,
    MissingProject,
    EmptyStream,
    StreamTimeout,
    Read,
    TooLarge,
    PrivateResponse,
    Policy,
    InvalidUsage,
    InvalidSchema,
}

/// Provider metering, independent of the count shown to SDK callers.
pub(crate) struct Usage {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub image_output: u64,
}

impl Usage {
    fn read(body: &[u8]) -> Result<Option<Self>, Failure> {
        #[derive(serde::Deserialize)]
        struct Native<'a> {
            #[serde(borrow, rename = "usageMetadata")]
            usage: Option<&'a serde_json::value::RawValue>,
        }
        let Some(raw) = serde_json::from_slice::<Native>(body)
            .map_err(|_| Failure::InvalidUsage)?
            .usage
        else {
            return Ok(None);
        };
        let metadata: Value = serde_json::from_str(raw.get()).map_err(|_| Failure::InvalidUsage)?;
        Self::from_metadata(&metadata).map(Some)
    }

    pub(crate) fn has_counters(metadata: &Value) -> bool {
        [
            "promptTokenCount",
            "cachedContentTokenCount",
            "candidatesTokenCount",
            "thoughtsTokenCount",
        ]
        .iter()
        .any(|k| !metadata[*k].is_null())
            || metadata["candidatesTokensDetails"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|v| v["modality"] == "IMAGE" && !v["tokenCount"].is_null())
                })
    }
    pub(crate) fn from_metadata(metadata: &Value) -> Result<Self, Failure> {
        if !metadata.is_object() {
            return Err(Failure::InvalidUsage);
        }
        let tokens = |field: &Value| match field {
            Value::Null => Ok(0),
            v => v
                .as_u64()
                .or_else(|| v.as_str()?.parse().ok())
                .ok_or(Failure::InvalidUsage),
        };
        let cached = tokens(&metadata["cachedContentTokenCount"])?;
        let input = tokens(&metadata["promptTokenCount"])?.saturating_sub(cached);
        let output = tokens(&metadata["candidatesTokenCount"])?
            .checked_add(tokens(&metadata["thoughtsTokenCount"])?)
            .ok_or(Failure::InvalidUsage)?;
        let image_output = metadata["candidatesTokensDetails"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| detail["modality"] == "IMAGE")
            .map(|detail| tokens(&detail["tokenCount"]))
            .transpose()?
            .unwrap_or(0);
        Ok(Self {
            input,
            output,
            cached,
            image_output,
        })
    }
}

impl Reply {
    pub(crate) fn local(tokens: usize, request_id: Option<String>) -> Self {
        Self::json(StatusCode::OK, json!({"totalTokens":tokens}), request_id)
    }

    pub(super) fn empty_stream() -> Self {
        Self {
            switch_account: true,
            same_account_retries: Some(3),
            ..Self::json(
                StatusCode::BAD_GATEWAY,
                json!({"error":"empty stream response from upstream"}),
                None,
            )
        }
    }

    fn json(status: StatusCode, body: Value, request_id: Option<String>) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        if let Some(value) = request_id
            .as_ref()
            .and_then(|id| HeaderValue::from_str(id).ok())
        {
            headers.insert("x-request-id", value);
        }
        Self {
            first_ms: None,
            live: None,
            status,
            headers,
            body: body.to_string().into_bytes(),
            request_id,
            clear_binding: false,
            insufficient_scope: false,
            switch_account: false,
            same_account_retries: None,
            hide_error: false,
            usage: None,
        }
    }
}

pub(crate) fn estimate(body: &Value) -> usize {
    std::iter::once(&body["systemInstruction"])
        .chain(body["contents"].as_array().into_iter().flatten())
        .flat_map(|msg| msg["parts"].as_array().into_iter().flatten())
        .filter_map(|part| part["text"].as_str())
        .map(|text| {
            let text = text.trim();
            let chars = text.chars().count();
            let ascii = text.bytes().filter(u8::is_ascii).count();
            if ascii >= chars - chars / 5 {
                chars.div_ceil(4)
            } else {
                chars
            }
        })
        .sum()
}

impl Account {
    async fn native_wire(
        &self,
        store: &Store,
        mut body: Value,
        action: Action,
    ) -> Result<Wire, Failure> {
        match action {
            Action::Count => {
                gemini_request::normalize(&mut body);
            }
            Action::Generate | Action::Stream => {
                if let Some(contents) = body.get_mut("contents").and_then(Value::as_array_mut) {
                    contents.retain(|msg| !msg["parts"].as_array().is_some_and(Vec::is_empty));
                }
            }
        };
        let oauth = self.kind == "oauth";
        match self.kind.as_str() {
            "oauth" | "apikey" => {
                let name = if oauth { "access_token" } else { "api_key" };
                let key = self
                    .fields
                    .credentials
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                gemini_request::prepare(
                    &self.fields,
                    &store.8.url_allowlist,
                    &self.model,
                    action,
                    oauth,
                    key,
                    body,
                )
            }
            "service_account" => {
                gemini_request::vertex(
                    store,
                    &self.id,
                    &self.fields,
                    self.proxy.as_ref(),
                    &self.model,
                    action,
                    body,
                )
                .await
            }
            _ => Err("Unsupported Gemini account type"),
        }
        .map_err(Failure::Build)
    }

    pub(crate) async fn native_once(
        &self,
        store: &Store,
        mut body: Value,
        action: Action,
        start: std::time::Instant,
        credits: bool,
    ) -> Result<Reply, Failure> {
        let wire = if self.antigravity_oauth() {
            if action == Action::Count {
                return Ok(Reply::local(0, None));
            }
            super::schema::request(&mut body, store.8.max_body_size.unwrap_or(256 << 20))?;
            self.antigravity_wire(&store.8.url_allowlist, body, credits)?
        } else {
            self.native_wire(store, body, action).await?
        };
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never());
        if let Some(proxy) = &self.proxy {
            builder = builder.proxy(proxy.route.clone());
        }
        let builder = models::check_destination(
            builder,
            &wire.url,
            store.8.url_allowlist.allow_private_hosts,
        )
        .await
        .map_err(|error| match error {
            models::ClientError::InvalidDestination => Failure::Build("Invalid Gemini destination"),
            models::ClientError::Unavailable => Failure::Connect,
        })?;
        let mut client = builder.connect_timeout(Duration::from_secs(10));
        let timeout = store.8.stream_timing.response_header_timeout;
        if timeout > 0 && action != Action::Stream {
            client = client.read_timeout(Duration::from_secs(timeout));
        }
        let sending = client
            .build()
            .map_err(|_| Failure::Build("Invalid Gemini client"))?
            .post(wire.url.clone())
            .headers(wire.headers.clone())
            .json(&wire.payload)
            .send();
        let mut response = if action == Action::Stream && timeout > 0 {
            tokio::time::timeout(Duration::from_secs(timeout), sending)
                .await
                .map_err(|_| Failure::Transport)?
        } else {
            sending.await
        }
        .map_err(|e| {
            if e.is_connect() {
                Failure::Connect
            } else {
                Failure::Transport
            }
        })?;
        let collect = action == Action::Generate
            && self.kind == "oauth"
            && wire.url.path() == "/v1internal:streamGenerateContent";
        let mut secret_url = wire.url.clone();
        if (collect || action == Action::Stream) && secret_url.query() == Some("alt=sse") {
            secret_url.set_query(None);
        }
        let secret = |s: &str| {
            probe_account::echoes_secret(
                &self.fields.credentials,
                Some(&secret_url),
                self.proxy.as_ref(),
                &wire.headers,
                s,
            )
        };
        let status = response.status();
        if self.antigravity_oauth()
            && status.as_u16() < 400
            && self.reset_internal_rounds(store).await.is_err()
        {
            eprintln!("Failed to reset Antigravity INTERNAL error count");
        }
        let request_id = ["x-request-id", "x-goog-request-id"]
            .into_iter()
            .find_map(|name| {
                dto::upstream_request_id(
                    response.headers(),
                    Some(&HeaderName::from_static(name)),
                    secret,
                )
            });
        let auth_scope = response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("insufficient_scope"));
        let mut headers =
            passthrough::response_headers(response.headers(), &store.8.response_headers);
        passthrough::remove_private_headers(&mut headers, secret);
        if let Some(id) = request_id
            .as_deref()
            .and_then(|v| HeaderValue::from_str(v).ok())
        {
            headers.insert("x-request-id", id);
        }
        if action == Action::Stream && status.is_success() {
            for name in [
                header::CONTENT_LENGTH,
                header::ETAG,
                header::CONTENT_ENCODING,
                HeaderName::from_static("content-md5"),
            ] {
                headers.remove(name);
            }
            return Ok(Reply {
                first_ms: None,
                live: Some(Live {
                    response,
                    url: secret_url,
                    headers: wire.headers,
                    oauth: self.kind == "oauth",
                }),
                status,
                headers,
                body: Vec::new(),
                request_id,
                clear_binding: false,
                insufficient_scope: false,
                switch_account: false,
                same_account_retries: None,
                hide_error: false,
                usage: None,
            });
        }
        let limit = store.8.response_read_limit();
        if collect && status.is_success() {
            let (body, usage, first_ms) = super::collect::response(
                &mut response,
                store.8.sse_limits.line(),
                limit,
                self.antigravity_oauth(),
                start,
                secret,
            )
            .await?;
            headers.remove(header::ETAG);
            headers.remove(header::CONTENT_LENGTH);
            headers.remove(header::CONTENT_ENCODING);
            headers.remove("content-md5");
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            return Ok(Reply {
                first_ms,
                live: None,
                status: StatusCode::OK,
                headers,
                body,
                usage,
                request_id,
                clear_binding: false,
                insufficient_scope: false,
                switch_account: false,
                same_account_retries: None,
                hide_error: false,
            });
        }
        let mut bytes = Vec::new();
        loop {
            let reading = response.chunk();
            let chunk = if action == Action::Stream && timeout > 0 {
                tokio::time::timeout(Duration::from_secs(timeout), reading)
                    .await
                    .map_err(|_| Failure::Read)?
            } else {
                reading.await
            };
            let Some(chunk) = chunk.map_err(|_| Failure::Read)? else {
                break;
            };
            if chunk.len() > limit - bytes.len() {
                return Err(Failure::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        if !(self.antigravity_oauth() && status.as_u16() >= 400)
            && !super::super::public_response_body(&bytes, secret)
        {
            return Err(Failure::PrivateResponse);
        }
        let insufficient_scope = status.as_u16() >= 400
            && self.kind == "oauth"
            && (auth_scope || {
                let lower = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
                lower.contains("insufficient authentication scopes")
                    || lower.contains("access_token_scope_insufficient")
            });
        if self.kind == "oauth" {
            #[derive(serde::Deserialize)]
            struct Wrapped<'a> {
                #[serde(borrow)]
                response: &'a serde_json::value::RawValue,
            }
            if let Ok(wrapper) = serde_json::from_slice::<Wrapped>(&bytes)
                && wrapper.response.get().starts_with(['{', '['])
            {
                bytes = wrapper.response.get().as_bytes().to_vec();
                headers.remove(header::ETAG);
                headers.remove("content-md5");
            }
        }
        headers
            .entry(header::CONTENT_TYPE)
            .or_insert(HeaderValue::from_static("application/json"));
        let usage = if status.is_success() {
            Usage::read(&bytes)?
        } else {
            None
        };
        Ok(Reply {
            first_ms: None,
            live: None,
            usage,
            status,
            headers,
            body: bytes,
            request_id,
            clear_binding: false,
            insufficient_scope,
            switch_account: false,
            same_account_retries: None,
            hide_error: false,
        })
    }
}
