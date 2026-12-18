use super::{Input, Mode, ProbeRequest};
use crate::accounts::anthropic_apikey::messages_url;
use crate::{
    Store,
    accounts::{
        dispatch,
        dto::PrivateFields,
        vertex::{self, Publisher},
    },
    proxies::ForwardProxy,
};
use axum::http::{HeaderMap, HeaderValue, header::CONTENT_TYPE};
use serde_json::{Value, json};

const DEFAULT_MODEL: &str = "claude-sonnet-4-6";

pub(in crate::accounts) fn test_model(
    fields: &PrivateFields,
    requested: &str,
    vertex: bool,
) -> String {
    let requested = if requested.is_empty() {
        DEFAULT_MODEL
    } else {
        requested
    };
    if let Some(mapped) = super::mapped_model(fields, requested) {
        return mapped;
    }
    if !vertex {
        return requested.to_owned();
    }
    vertex_model(requested)
}

pub(in crate::accounts) fn vertex_model(requested: &str) -> String {
    let canonical = match requested {
        "claude-haiku-4-5" => "claude-haiku-4-5-20251001",
        "claude-sonnet-4-5" => "claude-sonnet-4-5-20250929",
        "claude-opus-4-5" => "claude-opus-4-5-20251101",
        other => other.trim(),
    };
    if let Some((base, date)) = canonical.rsplit_once('-')
        && !base.is_empty()
        && date.len() == 8
        && date.bytes().all(|b| b.is_ascii_digit())
    {
        format!("{base}@{date}")
    } else {
        canonical.into()
    }
}

pub(in crate::accounts) fn payload(model: Option<&str>) -> Result<Value, &'static str> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Failed to create test payload")?;
    let mut uuid = [0; 16];
    getrandom::fill(&mut uuid).map_err(|_| "Failed to create test payload")?;
    let session = uuid::Builder::from_random_bytes(uuid).into_uuid();
    let user =
        json!({"device_id":hex::encode(bytes),"account_uuid":"","session_id":session}).to_string();
    let mut body = json!({
        "messages":[{"role":"user","content":[{"type":"text","text":"hi","cache_control":{"type":"ephemeral"}}]}],
        "system":[{"type":"text","text":"You are Claude Code, Anthropic's official CLI for Claude.","cache_control":{"type":"ephemeral"}}],
        "metadata":{"user_id":user},"max_tokens":1024,"temperature":1,"stream":true
    });
    if let Some(model) = model {
        body["model"] = model.into();
    } else {
        body["anthropic_version"] = "vertex-2023-10-16".into();
    }
    Ok(body)
}

pub(super) async fn vertex(
    store: &Store,
    id: &str,
    fields: &PrivateFields,
    request: &Input,
    proxy: Option<&ForwardProxy>,
) -> Result<ProbeRequest, &'static str> {
    let model = test_model(fields, &request.model_id, true);
    let payload = payload(None)?;
    let (url, name, bearer) =
        vertex::target(Publisher::Anthropic, store, id, fields, &model, proxy).await?;
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(name, bearer);
    Ok(ProbeRequest {
        mode: Mode::Claude,
        model,
        url,
        headers,
        payload,
    })
}

fn message_payload(model: &str) -> Value {
    json!({"model":model,"messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}],
        "max_tokens":1024,"temperature":1,"stream":true})
}

pub(in crate::accounts) fn oauth_endpoint(
    credentials: &crate::accounts::dto::Object,
) -> Result<(reqwest::Url, HeaderMap), &'static str> {
    let token = credentials
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|token| !token.trim().is_empty())
        .ok_or("No access token available")?;
    let mut bearer =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| "Invalid access token")?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(axum::http::header::AUTHORIZATION, bearer);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    headers.insert(
        "anthropic-beta",
        HeaderValue::from_static(dispatch::anthropic_oauth::BETA),
    );
    headers.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(dispatch::anthropic_oauth::USER_AGENT),
    );
    Ok((
        reqwest::Url::parse("https://api.anthropic.com/v1/messages?beta=true")
            .expect("fixed Anthropic endpoint"),
        headers,
    ))
}

pub(super) fn oauth(fields: &PrivateFields, selected: &str) -> Result<ProbeRequest, &'static str> {
    // The account modal applies model_mapping to API keys only. OAuth always uses the
    // provider's Messages endpoint, even when the imported account has a base URL.
    let model = if selected.is_empty() {
        DEFAULT_MODEL
    } else {
        selected
    };
    let (url, headers) = oauth_endpoint(&fields.credentials)?;
    Ok(ProbeRequest {
        mode: Mode::Claude,
        model: model.to_owned(),
        url,
        headers,
        payload: message_payload(model),
    })
}

pub(super) fn api_key(
    fields: &PrivateFields,
    request: &Input,
    key: &str,
    platform: &str,
    policy: &crate::gemini_config::UpstreamPolicy,
) -> Result<ProbeRequest, &'static str> {
    let raw = fields
        .credentials
        .get("base_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let coding = fields
        .credentials
        .get("account_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        == Some("coding");
    let provider_base = crate::accounts::cn_protocol::messages_default(platform, coding);
    let mounted;
    let raw = match raw {
        Some(base) if platform == "antigravity" => {
            mounted = format!("{}/antigravity", base.trim_end_matches('/'));
            &mounted
        }
        Some(base) => base,
        None => provider_base.unwrap_or("https://api.anthropic.com"),
    };
    let base = policy
        .validated_base(raw)
        .ok_or("Invalid Anthropic base URL")?;
    let url = messages_url(&base)?;
    let model = test_model(fields, &request.model_id, false);
    let payload = if provider_base.is_some() {
        message_payload(&model)
    } else {
        payload(Some(&model))?
    };
    let scheme = fields
        .extra
        .as_ref()
        .and_then(|extra| extra.get("anthropic_apikey_auth_scheme"))
        .and_then(Value::as_str);
    let scheme = scheme.filter(|_| platform == "anthropic" || provider_base.is_some());
    let (name, value) = if dispatch::uses_bearer(raw, scheme) {
        (
            "authorization",
            HeaderValue::from_str(&format!("Bearer {key}")),
        )
    } else {
        ("x-api-key", HeaderValue::from_str(key))
    };
    let mut value = value.map_err(|_| "Invalid Anthropic API key")?;
    value.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(name, value);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    const API_KEY_BETAS: &str = concat!(
        "claude-code-20250219,",
        "interleaved-thinking-2025-05-14,",
        "fine-grained-tool-streaming-2025-05-14"
    );
    if provider_base.is_none() {
        headers.insert("anthropic-beta", HeaderValue::from_static(API_KEY_BETAS));
    }
    if crate::accounts::header_overrides::eligible(platform, "apikey") {
        headers.extend(crate::accounts::header_overrides::effective(
            &fields.credentials,
        ));
    }
    Ok(ProbeRequest {
        mode: Mode::Claude,
        model,
        url,
        headers,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oauth_probe_uses_the_selected_model_and_only_the_provider_endpoint() {
        let mut fields: PrivateFields = serde_json::from_value(json!({"credentials":{
            "access_token":"synthetic-test-only","base_url":"https://fixture.invalid",
            "model_mapping":{"selected":"other"},"api_key":"synthetic-unused"
        }}))
        .unwrap();
        for (selected, expected) in [("selected", "selected"), ("", DEFAULT_MODEL)] {
            let probe = oauth(&fields, selected).unwrap();
            assert_eq!(
                probe.url.as_str(),
                "https://api.anthropic.com/v1/messages?beta=true"
            );
            assert_eq!(probe.model, expected);
            assert_eq!(probe.payload["model"], expected);
            assert_eq!(probe.payload["stream"], true);
            assert_eq!(probe.payload["messages"][0]["content"][0]["text"], "hi");
            let header = &probe.headers[axum::http::header::AUTHORIZATION];
            assert!(header.is_sensitive());
            assert_eq!(header, "Bearer synthetic-test-only");
            assert!(!probe.headers.contains_key("x-api-key"));
            assert_eq!(probe.headers["anthropic-beta"], "oauth-2025-04-20");
            assert!(!crate::accounts::probe_account::echoes_secret(
                &fields.credentials,
                Some(&probe.url),
                None,
                &probe.headers,
                "true"
            ));
            assert!(crate::accounts::probe_account::echoes_secret(
                &fields.credentials,
                Some(&probe.url),
                None,
                &probe.headers,
                "synthetic-test-only"
            ));
        }
        fields.credentials.remove("access_token");
        assert_eq!(oauth(&fields, "").err(), Some("No access token available"));
    }

    #[test]
    fn cloudflare_account_api_and_native_gateway_use_distinct_query_strings() {
        for (base, expected) in [
            (
                "https://api.cloudflare.com:443/client/v4/accounts/fixture/ai/",
                None,
            ),
            (
                "https://gateway.ai.cloudflare.com/v1/fixture/gateway/anthropic",
                Some("beta=true"),
            ),
            (
                "https://api.cloudflare.com/client/v4/accounts/fixture/other/ai",
                Some("beta=true"),
            ),
            (
                "https://api.cloudflare.com:9443/client/v4/accounts/fixture/ai",
                Some("beta=true"),
            ),
        ] {
            let url = messages_url(&reqwest::Url::parse(base).unwrap()).unwrap();
            assert!(url.path().ends_with("/v1/messages"));
            assert_eq!(url.query(), expected);
        }
    }

    #[test]
    fn cn_key_without_a_base_url_uses_its_provider_and_respects_the_allowlist() {
        let policy = crate::gemini_config::UpstreamPolicy::default();
        let request = Input::default();
        for (platform, account_mode, host, path) in [
            ("kimi", "coding", "api.kimi.com", "/coding/v1/messages"),
            ("kimi", "payg", "api.moonshot.cn", "/anthropic/v1/messages"),
            (
                "minimax",
                "payg",
                "api.minimaxi.com",
                "/anthropic/v1/messages",
            ),
            (
                "zhipu",
                "coding",
                "open.bigmodel.cn",
                "/api/anthropic/v1/messages",
            ),
        ] {
            let fields =
                serde_json::from_value(json!({"credentials":{"account_mode":account_mode}}))
                    .unwrap();
            let probe = api_key(&fields, &request, "synthetic", platform, &policy).unwrap();
            assert_eq!(probe.url.host_str(), Some(host));
            assert_eq!(probe.url.path(), path);
        }
        let fields = serde_json::from_value(
            json!({"credentials":{"base_url":"https://unlisted.example.test"}}),
        )
        .unwrap();
        assert!(api_key(&fields, &request, "synthetic", "deepseek", &policy).is_err());
    }

    #[test]
    fn vertex_mapping_precedes_date_normalization() {
        let fields = serde_json::from_value(json!({"credentials":{"model_mapping":{
            "fixture":"pinned-20220101","fixture-*":"wildcard","fixture-exact":"exact"
        }}}))
        .unwrap();
        for (input, want) in [
            ("", "claude-sonnet-4-6"),
            ("fixture", "pinned-20220101"),
            (" fixture-exact ", "exact"),
            ("fixture-any", "wildcard"),
            ("claude-haiku-4-5", "claude-haiku-4-5@20251001"),
            ("dated-12345678", "dated@12345678"),
            ("dated@12345678", "dated@12345678"),
        ] {
            assert_eq!(test_model(&fields, input, true), want);
        }
        let body = payload(None).unwrap();
        assert_eq!(body["anthropic_version"], "vertex-2023-10-16");
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["content"][0]["text"], "hi");
        assert!(body.get("model").is_none());
    }
}
