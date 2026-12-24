//! Codex Proxy RS 63955e6d protocol boundary. Only mutate per-attempt copies.
mod chat;
mod context;
mod http;
mod request;
mod response;
mod search_history;
mod search_tools;
#[cfg(test)]
mod upstream_tests;
mod usage;
mod websocket;

pub(super) use chat::{Stream as ChatStream, completion as chat_completion, translate_chat};
pub(super) use websocket::frame as websocket_frame;

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, header};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub(super) use response::is_replaceable_response_prelude;

pub(super) fn is_codex(account: &super::Account) -> bool {
    account.platform == "openai"
        && account.oauth.is_some()
        && account.protocol == crate::accounts::openai_ws::Protocol::Responses
}

fn public_responses(url: &reqwest::Url) -> bool {
    matches!(url.scheme(), "https" | "wss")
        && url.host_str() == Some("api.openai.com")
        && url.port_or_known_default() == Some(443)
        && matches!(
            url.path().trim_end_matches('/'),
            "/v1/responses" | "/v1/responses/compact"
        )
}

pub(super) fn uses_adapter(account: &super::Account) -> bool {
    is_codex(account)
        || account.platform == "openai"
            && account.protocol == crate::accounts::openai_ws::Protocol::Responses
            && public_responses(&account.destination.url)
}

// Apply the provider's completeness test before EasyApi's stricter tariff checks.
// A partial record cannot be treated as a valid zero-cost completion.
pub(super) fn complete_usage(raw: &Value) -> bool {
    usage::extract_usage(raw).is_some_and(|counters| usage::counters_complete(raw, counters))
}

fn sampler(headers: &HeaderMap) -> bool {
    matches!(
        headers
            .get("x-codex-guardian")
            .and_then(|v| v.to_str().ok()),
        Some("classifier" | "housekeeper")
    )
}

pub(super) struct Context {
    installation: String,
    changed_account: bool,
    sampler: bool,
    routing_hint: Option<HeaderValue>,
}

impl Context {
    pub(super) fn new(
        account: &super::Account,
        inbound: &HeaderMap,
        changed_account: bool,
    ) -> Self {
        let installation = context::installation_id(&account.id, &account.overrides);
        let guardian = if account.overrides.contains_key("x-codex-guardian") {
            &account.overrides
        } else {
            inbound
        };
        Self {
            installation,
            changed_account,
            sampler: sampler(guardian),
            routing_hint: None,
        }
    }

    pub(super) fn project(&mut self, fields: &mut Map<String, Value>) {
        context::project_body(
            fields,
            &self.installation,
            self.changed_account,
            self.sampler,
        );
        self.routing_hint = routing_hint(fields);
    }

    pub(super) fn headers(&self, headers: &mut HeaderMap, request_id: &str) {
        context::project_headers(headers, &self.installation, self.changed_account);
        if !headers.contains_key("x-codex-guardian")
            && let Some(hint) = &self.routing_hint
        {
            headers.insert("x-codex-routing-hint", hint.clone());
        }
        if !headers.contains_key("x-client-request-id") {
            let value = headers
                .get("thread-id")
                .or_else(|| headers.get("session-id"))
                .cloned()
                .or_else(|| HeaderValue::from_str(request_id).ok());
            if let Some(id) = value {
                headers.insert("x-client-request-id", id);
            }
        }
    }
}

fn routing_hint(fields: &Map<String, Value>) -> Option<HeaderValue> {
    let model = fields.get("model")?.as_str()?;
    let hint = match fields.get("service_tier").and_then(Value::as_str) {
        Some(tier) => format!("model={model};tier={tier}"),
        None => format!("model={model}"),
    };
    HeaderValue::from_str(&hint).ok()
}

pub(super) fn websocket_headers(account: &super::Account, headers: &mut HeaderMap) {
    let installation = context::installation_id(&account.id, &account.overrides);
    context::project_headers(headers, &installation, false);
    // A connection can serve several turns. The handshake must not pin a turn token.
    headers.remove("x-codex-turn-state");
    headers.insert(
        "openai-beta",
        HeaderValue::from_static("responses_websockets=2026-02-06"),
    );
}

// Options consumed by the Codex adapter. They must never reach a different upstream
// through the WebSocket passthrough map without the original admission checks.
pub(super) fn codex_option(name: &str) -> bool {
    matches!(
        name,
        "max_tokens"
            | "max_completion_tokens"
            | "frequency_penalty"
            | "presence_penalty"
            | "chat_template_kwargs"
            | "safety_identifier"
            | "prompt_cache_options"
            | "stop_sequences"
            | "request_country"
    )
}

pub(super) fn normalize(body: &mut Map<String, Value>, lite: bool) {
    request::normalize_non_codex_request_body(body);
    search_history::normalize_body(body, lite);
    request::normalize_codex_request_body(body);
    body.entry("request_country").or_insert(Value::Null);
    request::normalize_codex_outbound_input(body);
}

pub(super) fn http_body(
    body: &mut Map<String, Value>,
    lite: bool,
    compact: bool,
    translated: bool,
) -> HashMap<String, String> {
    let aliases = translated_tools(body, translated, true);
    normalize(body, lite);
    http_framing(body, compact);
    aliases
}

// Public Responses and OAuth share the basic encoder. OAuth-only client cleanup,
// history repair, account identity and compression never apply to an API key.
pub(super) fn public_body(body: &mut Map<String, Value>) {
    request::normalize_codex_request_body(body);
}

pub(super) fn public_http_body(
    body: &mut Map<String, Value>,
    compact: bool,
    translated: bool,
) -> HashMap<String, String> {
    let aliases = translated_tools(body, translated, false);
    public_body(body);
    http_framing(body, compact);
    aliases
}

fn translated_tools(
    body: &mut Map<String, Value>,
    translated: bool,
    oauth: bool,
) -> HashMap<String, String> {
    if !translated {
        return HashMap::new();
    }
    chat::shorten_translated_call_ids(body);
    if oauth {
        chat::normalize_translated_codex_service_tier(body);
    }
    chat::normalize_translated_tool_names(body)
}

fn http_framing(body: &mut Map<String, Value>, compact: bool) {
    if compact {
        body.remove("stream");
        body.remove("store");
    } else {
        body.insert("stream".into(), true.into());
    }
}

fn connection_options(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(','))
        .map(|s| s.trim().to_ascii_lowercase())
        .collect()
}

pub(super) fn safe_client_headers(
    source: &HeaderMap,
    caller_key: &str,
    account: &super::Account,
) -> HeaderMap {
    let mut safe = HeaderMap::new();
    for (name, value) in &client_headers(source) {
        if account.oauth.is_none()
            && !matches!(
                name.as_str(),
                "user-agent"
                    | "openai-beta"
                    | "x-client-request-id"
                    | "x-codex-beta-features"
                    | "x-openai-internal-codex-responses-lite"
            )
        {
            continue;
        }
        if let Ok(text) = value.to_str()
            && !text.trim().is_empty()
            && (caller_key.is_empty() || !text.contains(caller_key))
            && !account.echoes_credential(text)
        {
            safe.append(name, value.clone());
        }
    }
    safe
}

pub(super) fn client_headers(source: &HeaderMap) -> HeaderMap {
    let options = connection_options(source);
    let mut out = HeaderMap::new();
    for (key, value) in source {
        let name = key.as_str();
        if !http::is_transport_managed_request_header(name)
            && !http::is_downstream_environment_request_header(name)
            && !options.iter().any(|n| n == name)
            && matches!(
                name,
                "accept-language"
                    | "user-agent"
                    | "originator"
                    | "version"
                    | "openai-beta"
                    | "x-client-request-id"
                    | "x-codex-beta-features"
                    | "session-id"
                    | "thread-id"
                    | "x-codex-window-id"
                    | "x-codex-parent-thread-id"
                    | "x-openai-subagent"
                    | "x-openai-memgen-request"
                    | "x-codex-turn-metadata"
                    | "x-codex-guardian"
                    | "x-openai-internal-codex-responses-lite"
            )
        {
            out.append(key, value.clone());
        }
    }
    if !out.contains_key("session-id")
        && !options
            .iter()
            .any(|n| matches!(n.as_str(), "session-id" | "session_id"))
        && let Some(value) = source.get("session_id")
    {
        out.insert("session-id", value.clone());
    }
    out
}

pub(super) fn filter_response(source: &HeaderMap, headers: &mut HeaderMap) {
    let options = connection_options(source);
    let blocked: Vec<_> = headers
        .keys()
        .filter(|k| {
            *k != header::CONTENT_TYPE
                && !http::response_header_is_forwardable(k.as_str(), &options)
        })
        .cloned()
        .collect();
    for name in blocked {
        headers.remove(name);
    }
}

// Encode a fresh copy on every attempt so fallback and receipts never see compressed data.
pub(super) async fn encode(
    url: &reqwest::Url,
    headers: &mut HeaderMap,
    body: Bytes,
) -> std::io::Result<Bytes> {
    headers.remove(header::CONTENT_ENCODING);
    if url.scheme() != "https"
        || url.host_str() != Some("chatgpt.com")
        || url.path().trim_end_matches('/') != "/backend-api/codex/responses"
        || sampler(headers)
    {
        return Ok(body);
    }
    let bytes =
        tokio::task::spawn_blocking(move || zstd::stream::encode_all(body.as_ref(), 3)).await??;
    headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("zstd"));
    Ok(bytes.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn oauth_wire_preserves_original_and_explicit_options() {
        for text in ["  ", " hello "] {
            let original = json!({"input":text,"store":true,"stream":false,"reasoning":{"effort":"none"},
                "max_tokens":7,"max_completion_tokens":4,"max_output_tokens":3,"temperature":0.7,
                "stream_options":{"include_usage":true,"include_obfuscation":false},
                "metadata":{"x":true},"unknown":{"temperature":1}});
            let mut body = original.as_object().unwrap().clone();
            http_body(&mut body, false, false, false);
            assert_eq!(
                body["input"],
                json!([{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}])
            );
            assert_eq!(body["store"], true);
            assert_eq!(body["stream"], true);
            assert_eq!(body["reasoning"]["effort"], "none");
            assert_eq!(body["stream_options"], json!({"include_obfuscation":false}));
            assert_eq!(body["unknown"], original["unknown"]);
            for k in [
                "max_tokens",
                "max_completion_tokens",
                "max_output_tokens",
                "temperature",
                "metadata",
            ] {
                assert!(!body.contains_key(k));
                assert!(original.get(k).is_some());
            }
            assert_eq!(original["input"], text);
            assert_eq!(original["stream"], false);
        }
    }

    #[test]
    fn history_preserves_references_and_nested_business_fields() {
        let mut doc = json!({"input":[{"type":"item_reference","id":"item_keep"},
            {"type":"message","id":"item_keep","role":"system","content":"hello"},
            {"type":"message","id":"item_drop","role":"assistant","content":"ok"},
            {"type":"reasoning","encrypted_content":"fixture","status":"completed","content":[1]},
            {"type":"function_call_output","prompt_cache_breakpoint":true,"output":[{"prompt_cache_breakpoint":true,"value":{"prompt_cache_breakpoint":true}}]}]});
        normalize(doc.as_object_mut().unwrap(), false);
        assert_eq!(doc["store"], false);
        assert_eq!(doc["input"][1]["id"], "item_keep");
        assert_eq!(doc["input"][1]["role"], "developer");
        assert!(doc["input"][2].get("id").is_none());
        assert_eq!(
            doc["input"][3],
            json!({"type":"reasoning","encrypted_content":"fixture"})
        );
        assert_eq!(
            doc["input"][4],
            json!({"type":"function_call_output","output":[{"value":{"prompt_cache_breakpoint":true}}]})
        );
    }

    #[test]
    fn search_declaration_respects_lite_and_continuation() {
        for lite in [true, false] {
            let mut doc =
                json!({"input":[{"type":"web_search_call"},{"type":"compaction_trigger"}]});
            let mut continuation = doc.clone();
            continuation["previous_response_id"] = "resp_synthetic".into();
            normalize(continuation.as_object_mut().unwrap(), lite);
            assert!(continuation.get("tools").is_none());
            assert_eq!(continuation["input"], doc["input"]);
            normalize(doc.as_object_mut().unwrap(), lite);
            let first = doc.clone();
            normalize(doc.as_object_mut().unwrap(), lite);
            assert_eq!(doc, first);
            let decl = if lite {
                assert_eq!(doc["input"][2]["type"], "compaction_trigger");
                &doc["input"][1]
            } else {
                &doc
            };
            assert_eq!(
                decl["tools"],
                json!([{"type":"web_search","external_web_access":false}])
            );
            assert_eq!(doc["tool_choice"], "none");
        }
    }

    #[test]
    fn chat_aliases_roundtrip_with_collisions_and_paired_ids() {
        let id = "x".repeat(75);
        let mut doc = json!({"tools":[{"type":"function","name":"a/b"},{"type":"function","name":"a_b"}],
            "input":[{"type":"function_call","name":"a/b","call_id":id},{"type":"function_call_output","call_id":id}],"service_tier":"auto"});
        let aliases = http_body(doc.as_object_mut().unwrap(), false, false, true);
        assert!(doc.get("service_tier").is_none());
        assert_eq!(doc["input"][0]["call_id"], doc["input"][1]["call_id"]);
        assert_eq!(doc["input"][0]["call_id"].as_str().unwrap().len(), 64);
        let alias = doc["tools"][0]["name"].as_str().unwrap();
        assert_ne!(alias, "a_b");
        assert_eq!(aliases[alias], "a/b");
        assert_eq!(doc["input"][0]["name"], alias);
    }

    #[test]
    fn headers_never_forward_connection_options_or_credentials() {
        let mut input = HeaderMap::new();
        for name in [
            "authorization",
            "cookie",
            "x-api-key",
            "set-cookie",
            "x-stainless-os",
            "cf-access-token",
            "session_id",
            "x-client-request-id",
            "openai-beta",
        ] {
            input.insert(name, HeaderValue::from_static("fixture"));
        }
        input.insert(
            header::CONNECTION,
            HeaderValue::from_static("X-Client-Request-Id"),
        );
        let out = client_headers(&input);
        assert_eq!(out.len(), 2);
        assert_eq!(out["session-id"], "fixture");
        assert!(!out.contains_key("session_id"));
        assert!(out.contains_key("openai-beta"));
        let mut response = input.clone();
        filter_response(&input, &mut response);
        for name in [
            "authorization",
            "cookie",
            "x-api-key",
            "set-cookie",
            "connection",
            "x-client-request-id",
        ] {
            assert!(!response.contains_key(name));
        }
    }

    #[tokio::test]
    async fn compress_only_codex_sse_and_always_retry_from_plaintext() {
        let body = Bytes::from_static(br#"{"input":[]}"#);
        let mut headers = HeaderMap::new();
        let url = "https://chatgpt.com/backend-api/codex/responses"
            .parse()
            .unwrap();
        for _ in 0..2 {
            let encoded = encode(&url, &mut headers, body.clone()).await.unwrap();
            assert_eq!(headers[header::CONTENT_ENCODING], "zstd");
            assert_eq!(zstd::stream::decode_all(encoded.as_ref()).unwrap(), body);
        }
        for url in [
            "https://example.invalid/v1/responses",
            "https://chatgpt.com/backend-api/codex/responses/compact",
        ] {
            assert_eq!(
                encode(&url.parse().unwrap(), &mut headers, body.clone())
                    .await
                    .unwrap(),
                body
            );
            assert!(!headers.contains_key(header::CONTENT_ENCODING));
        }
    }

    #[test]
    fn prelude_never_allows_retry_after_usage_or_output() {
        use super::super::http_bridge::unbilled_prelude;
        for kind in [
            "response.created",
            "response.metadata",
            "codex.rate_limits",
            "codex.response.metadata",
        ] {
            assert!(unbilled_prelude(kind, &json!({})));
            assert!(!unbilled_prelude(
                kind,
                &json!({"response":{"usage":{"output_tokens":1}}})
            ));
            assert!(!unbilled_prelude(
                kind,
                &json!({"response":{"output":[{"type":"message"}]}})
            ));
        }
    }

    #[test]
    fn session_metadata_is_scoped_on_failover_without_touching_tool_arguments() {
        let identity = context::installation_id("synthetic-account", &HeaderMap::new());
        assert_eq!(
            identity,
            context::installation_id("synthetic-account", &HeaderMap::new())
        );
        assert_ne!(
            identity,
            context::installation_id("replacement", &HeaderMap::new())
        );
        let raw = json!({"workspace":"示例🌱","installationId":"client","thread_id":"thread",
            "turn_state":"stale","account_id":"old","response_id":"resp_old"})
        .to_string();
        let arguments = json!({"account_id":"business","turn_state":"text"});
        let mut body = json!({"previous_response_id":"resp_validated",
            "input":[{"type":"function_call","arguments":arguments}],
            "client_metadata":{"installationId":"client","thread-id":"thread","turn_state":"old",
            "ws_request_header_session-id":"client","accountId":"old","x-codex-turn-metadata":raw}});
        context::project_body(body.as_object_mut().unwrap(), &identity, true, false);
        let meta = &body["client_metadata"];
        assert_eq!(meta["installationId"], identity);
        assert_eq!(meta["x-codex-installation-id"], identity);
        for key in [
            "accountId",
            "thread-id",
            "turn_state",
            "ws_request_header_session-id",
        ] {
            assert!(meta.get(key).is_none());
        }
        let turn = meta["x-codex-turn-metadata"].as_str().unwrap();
        assert!(turn.is_ascii());
        assert_eq!(
            serde_json::from_str::<Value>(turn).unwrap(),
            json!({"workspace":"示例🌱","installationId":identity})
        );
        assert_eq!(body["input"][0]["arguments"], arguments);
        assert_eq!(body["previous_response_id"], "resp_validated");
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-codex-turn-metadata",
            HeaderValue::from_bytes(raw.as_bytes()).unwrap(),
        );
        headers.insert("session-id", HeaderValue::from_static("client"));
        headers.insert("x-codex-turn-state", HeaderValue::from_static("stale"));
        context::project_headers(&mut headers, &identity, true);
        assert!(!headers.contains_key("session-id"));
        assert!(!headers.contains_key("x-codex-turn-state"));
        assert_eq!(headers["x-codex-installation-id"], identity);
    }

    #[test]
    fn ws_frame_and_http_projection_use_the_same_input() {
        let original = json!({"model":"mapped","input":" hi ","store":true,"max_output_tokens":2,
            "stream_options":{"include_usage":true,"include_obfuscation":false}});
        let mut frame = original.as_object().unwrap().clone();
        let mut post = frame.clone();
        normalize(&mut frame, false);
        http_body(&mut post, false, false, false);
        assert_eq!(post.remove("stream"), Some(true.into()));
        assert_eq!(frame, post);
        let wire = websocket_frame(&frame).unwrap();
        assert!(wire.starts_with(r#"{"type":"response.create","#));
        frame.insert("type".into(), "response.create".into());
        assert_eq!(websocket_frame(&frame).unwrap(), wire);
        let doc: Value = serde_json::from_str(&wire).unwrap();
        assert_eq!(doc, Value::Object(frame));
        assert_eq!(doc["input"][0]["content"][0]["text"], " hi ");
        assert!(doc.get("max_output_tokens").is_none());
        assert_eq!(doc["store"], true);
        let mut compact = original.as_object().unwrap().clone();
        http_body(&mut compact, false, true, false);
        assert!(!compact.contains_key("stream"));
        assert!(!compact.contains_key("store"));
    }

    #[tokio::test]
    async fn guardian_sampler_keeps_uncompressed_body_and_no_installation_header() {
        let url = "https://chatgpt.com/backend-api/codex/responses"
            .parse()
            .unwrap();
        let mut headers = HeaderMap::new();
        let bytes = Bytes::from_static(b"{}");
        for role in ["classifier", "housekeeper"] {
            headers.insert("x-codex-guardian", HeaderValue::from_static(role));
            context::project_headers(&mut headers, "fixture", false);
            assert!(!headers.contains_key("x-codex-installation-id"));
            assert_eq!(
                encode(&url, &mut headers, bytes.clone()).await.unwrap(),
                bytes
            );
            assert!(!headers.contains_key(header::CONTENT_ENCODING));
        }
    }

    #[test]
    fn websocket_options_are_consumed_without_requiring_private_passthrough() {
        use super::super::paid::Turn;
        let mut request = json!({"type":"response.create", "model":"gpt-4.1-mini","input":"hi",
            "request_country":"JP", "max_tokens":1,"max_completion_tokens":7,
            "frequency_penalty":0.2,"presence_penalty":0,"chat_template_kwargs":{},
            "safety_identifier":"fixture","prompt_cache_options":{},"stop_sequences":[]});
        let turn = Turn::parse(&request.to_string(), false)
            .ok()
            .expect("valid turn");
        assert!(!turn.requires_passthrough());
        let mut payload = turn.payload("gpt-4.1-mini");
        normalize(&mut payload, false);
        assert_eq!(payload["request_country"], "JP");
        assert!(
            !payload
                .keys()
                .any(|field| field != "request_country" && codex_option(field))
        );
        request["max_tokens"] = (-1).into();
        assert!(Turn::parse(&request.to_string(), false).is_err());
    }

    #[test]
    fn public_responses_uses_base_encoder_only_and_never_selects_a_custom_endpoint() {
        for (url, enabled) in [
            ("https://api.openai.com/v1/responses", true),
            ("wss://api.openai.com/v1/responses", true),
            ("https://api.openai.com/v1/responses/compact", true),
            ("https://api.openai.com:8443/v1/responses", false),
            ("https://example.invalid/v1/responses", false),
            ("https://api.openai.com/v1/embeddings", false),
            ("https://api.openai.com/v1/chat/completions", false),
        ] {
            assert_eq!(public_responses(&url.parse().unwrap()), enabled);
        }
        let mut doc = json!({"input":"hi","max_output_tokens":1,"top_p":0.9,"metadata":{"k":"v"},
            "service_tier":"auto","stream":false,"temperature":0.1});
        public_http_body(doc.as_object_mut().unwrap(), false, true);
        assert_eq!(doc["stream"], true);
        assert_eq!(doc["input"][0]["role"], "user");
        assert_eq!(doc["top_p"], json!(0.9));
        assert_eq!(doc["service_tier"], "auto");
        assert_eq!(doc["metadata"]["k"], "v");
        for field in [
            "max_output_tokens",
            "temperature",
            "request_country",
            "client_metadata",
        ] {
            assert!(doc.get(field).is_none(), "{field}");
        }
    }
}
