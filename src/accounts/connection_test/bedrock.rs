#[cfg(test)]
use super::{Mode, ProbeRequest, mapped_model};
use crate::accounts::{dto::Object, vertex::PATH_SEGMENT};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{SignableBody, SignableRequest, SigningSettings, sign},
    sign::v4,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use percent_encoding::utf8_percent_encode;
use reqwest::Url;
use serde_json::Value;
use std::time::SystemTime;
#[cfg(test)]
use {crate::accounts::dto::PrivateFields, serde_json::json};

const MODEL_SEGMENT: &percent_encoding::AsciiSet = &PATH_SEGMENT.add(b':');

#[cfg(test)]
mod models;
#[cfg(test)]
mod tests;

fn credential<'a>(fields: &'a Object, key: &str) -> &'a str {
    fields.get(key).and_then(Value::as_str).unwrap_or("")
}
fn region(fields: &Object) -> &str {
    match credential(fields, "aws_region") {
        "" => "us-east-1",
        s => s,
    }
}
fn cross_region(region: &str) -> &str {
    match region {
        "ap-northeast-1" => "jp",
        "ap-southeast-2" => "au",
        "global" => "global",
        r if r.starts_with("ap-") => "apac",
        r if r.starts_with("us-gov") => "us-gov",
        r if r.starts_with("eu-") => "eu",
        _ => "us",
    }
}
#[cfg(test)]
pub(super) fn build(fields: &PrivateFields, requested: &str) -> Result<ProbeRequest, &'static str> {
    let requested = if requested.is_empty() {
        "claude-sonnet-4-6"
    } else {
        requested
    };
    let mapped = mapped_model(fields, requested);
    let (model, url) = mapped_destination(
        &fields.credentials,
        mapped.as_deref().unwrap_or(requested),
        mapped.is_some(),
    )?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    Ok(ProbeRequest {
        model,
        mode: Mode::Bedrock,
        url,
        headers,
        payload: json!({
            "anthropic_version":"bedrock-2023-05-31","messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}],"max_tokens":256,"temperature":1
        }),
    })
}

#[cfg(test)]
pub(in crate::accounts) fn mapped_destination(
    fields: &Object,
    target: &str,
    matched: bool,
) -> Result<(String, Url), &'static str> {
    let model = target.trim();
    destination(
        fields,
        if matched {
            models::legacy_alias(model)
        } else {
            model
        },
    )
}

pub(in crate::accounts) fn destination(
    fields: &Object,
    resolved: &str,
) -> Result<(String, Url), &'static str> {
    let region = region(fields);
    if region.len() > 63
        || region.starts_with('-')
        || region.ends_with('-')
        || !region
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err("Invalid Bedrock region");
    }
    if matches!(resolved, "" | "." | "..") {
        return Err("Unsupported Bedrock model");
    }
    let model = match resolved.split_once('.') {
        Some(("us" | "eu" | "apac" | "jp" | "au" | "us-gov" | "global", tail)) => {
            let prefix = if credential(fields, "aws_force_global") == "true" {
                "global"
            } else {
                cross_region(region)
            };
            format!("{prefix}.{tail}")
        }
        _ => resolved.to_owned(),
    };
    let segment = utf8_percent_encode(&model, MODEL_SEGMENT).to_string();
    let suffix = if region.starts_with("cn-") {
        "amazonaws.com.cn"
    } else {
        "amazonaws.com"
    };
    let url = Url::parse(&format!(
        "https://bedrock-runtime.{region}.{suffix}/model/{segment}/invoke"
    ))
    .map_err(|_| "Invalid Bedrock URL")?;
    Ok((model, url))
}

pub(in crate::accounts) fn authorize(
    fields: &Object,
    url: &Url,
    body: &str,
    now: SystemTime,
    headers: &mut HeaderMap,
) -> Result<(), &'static str> {
    authorize_request(fields, url, Some(body), now, headers)
}

pub(in crate::accounts) fn authorize_request(
    fields: &Object,
    url: &Url,
    body: Option<&str>,
    now: SystemTime,
    headers: &mut HeaderMap,
) -> Result<(), &'static str> {
    if credential(fields, "auth_mode") == "apikey" {
        let key = credential(fields, "api_key");
        if key.is_empty() {
            return Err("No API key available");
        }
        let mut value = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| "Invalid Bedrock API key")?;
        value.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, value);
        return Ok(());
    }
    let id = credential(fields, "aws_access_key_id");
    let secret = credential(fields, "aws_secret_access_key");
    let session = credential(fields, "aws_session_token");
    if id.is_empty() {
        return Err("Failed to create Bedrock signer: aws_access_key_id not found in credentials");
    }
    if secret.is_empty() {
        return Err(
            "Failed to create Bedrock signer: aws_secret_access_key not found in credentials",
        );
    }
    let invalid = "Failed to sign Bedrock request";
    if !id
        .bytes()
        .all(|c| c.is_ascii_graphic() && !b"/,=".contains(&c))
        || !session.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(invalid);
    }
    let identity = Credentials::new(
        id,
        secret,
        (!session.is_empty()).then(|| session.into()),
        None,
        "Bedrock account",
    )
    .into();
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(region(fields))
        .name("bedrock")
        .time(now)
        .settings(SigningSettings::default())
        .build()
        .map_err(|_| invalid)?
        .into();
    let len = body.map(str::len).unwrap_or(0).to_string();
    let signed_headers = [
        ("content-length", len.as_str()),
        ("content-type", "application/json"),
    ];
    let request = SignableRequest::new(
        if body.is_some() { "POST" } else { "GET" },
        url.as_str(),
        signed_headers
            .into_iter()
            .take(if body.is_some() { 2 } else { 0 }),
        SignableBody::Bytes(body.unwrap_or_default().as_bytes()),
    )
    .map_err(|_| invalid)?;
    // The SDK's TRACE event prints the canonical request, including the session token.
    let signed = tracing_core::dispatcher::with_default(&tracing_core::Dispatch::none(), || {
        sign(request, &params)
    })
    .map_err(|_| invalid)?;
    let (instructions, _) = signed.into_parts();
    if let Some(body) = body {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(body.len()));
    }
    for (name, value) in instructions.headers() {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid)?;
        let mut value = HeaderValue::from_str(value).map_err(|_| invalid)?;
        value.set_sensitive(name == header::AUTHORIZATION || name == "x-amz-security-token");
        headers.insert(name, value);
    }
    Ok(())
}

pub(in crate::accounts) fn echoes_credentials(
    credentials: &super::super::dto::Object,
    text: &str,
) -> bool {
    [
        "aws_secret_access_key",
        "aws_session_token",
        "aws_access_key_id",
    ]
    .into_iter()
    .filter_map(|name| credentials.get(name)?.as_str())
    .map(str::trim)
    .any(|v| !v.is_empty() && text.contains(v))
}

pub(in crate::accounts) fn preview(body: &Value) -> Result<&str, &'static str> {
    let invalid = "Invalid Bedrock response";
    if !body.is_null() && !body.is_object() {
        return Err(invalid);
    }
    let empty = "(empty response)";
    if body["content"].is_null() {
        return Ok(empty);
    }
    let content = body["content"].as_array().ok_or(invalid)?;
    for block in content {
        if !block.is_null()
            && (!block.is_object() || !block["text"].is_null() && !block["text"].is_string())
        {
            return Err(invalid);
        }
    }
    Ok(content
        .first()
        .and_then(|block| block["text"].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(empty))
}
