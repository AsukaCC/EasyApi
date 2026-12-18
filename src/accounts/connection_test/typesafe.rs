use super::{Input, Mode, ProbeRequest};
use crate::{
    accounts::{dto::PrivateFields, oauth_response},
    gemini_config::UpstreamPolicy,
};
use axum::http::{HeaderMap, HeaderValue, header};
use serde_json::json;

const MODEL: &str = "jev-latest";

pub(crate) fn endpoint(raw: &str, policy: &UpstreamPolicy) -> Option<reqwest::Url> {
    let base = raw.trim().trim_end_matches('/');
    let base = if base
        .as_bytes()
        .last_chunk::<3>()
        .is_some_and(|s| s.eq_ignore_ascii_case(b"/v1"))
    {
        base[..base.len() - 3].trim_end_matches('/')
    } else {
        base
    };
    let mut url = policy.validated_base(if raw.trim().is_empty() {
        "https://api.typesafe.ai"
    } else {
        base
    })?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["v1", "systemone"]);
    Some(url)
}

pub(super) fn build(
    fields: &PrivateFields,
    request: &Input,
    key: &str,
    policy: &UpstreamPolicy,
) -> Result<ProbeRequest, &'static str> {
    let raw = fields
        .credentials
        .get("base_url")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let url = endpoint(raw, policy).ok_or("Invalid base URL")?;
    let key = key.trim();
    if key.is_empty() {
        return Err("No API key available");
    }
    let mut token =
        HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| "Invalid API key")?;
    token.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, token);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let state = match request.prompt.trim() {
        "" => "Sub2API connection test",
        s => s,
    };
    let payload = json!({"model":MODEL,"state":state,"questions":{"connection_test":{"type":"noul","instructions":"Is this text a connection test?"}}});
    Ok(ProbeRequest {
        model: MODEL.into(),
        mode: Mode::TypeSafe,
        url,
        headers,
        payload,
    })
}

pub(super) async fn preview(
    response: reqwest::Response,
    echoes_secret: impl Fn(&str) -> bool,
) -> Result<String, &'static str> {
    let bytes = oauth_response::read_bytes(response, 4 << 20)
        .await
        .map_err(|e| e.message())?;
    let invalid = "Invalid System One response";
    let body = std::str::from_utf8(&bytes).map_err(|_| invalid)?;
    let raw: &serde_json::value::RawValue = serde_json::from_str(body).map_err(|_| invalid)?;
    if !raw.get().starts_with('{') {
        return Err(invalid);
    }
    if !super::super::dispatch::public_response_body(&bytes, echoes_secret) {
        return Err("Upstream response contains credentials");
    }
    Ok(body[..body.floor_char_boundary(2000.min(body.len()))].to_owned())
}
