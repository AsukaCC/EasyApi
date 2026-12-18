//! TypeSafe's synchronous System One wire protocol.
mod request;

use super::{dispatch::Reply, *};
use crate::personal_keys::gateway::{
    TextTokens, error_events::Provider, ingress::ModerationPrincipal,
};
use axum::body::Bytes;
use sha2::{Digest, Sha256};

pub(in crate::personal_keys::gateway) const MODEL: &str = "jev-latest";

pub(in crate::personal_keys::gateway::responses_ws) fn platform_error() -> Error {
    Error::new(
        404,
        "not_found_error",
        "System One is only available for TypeSafe groups",
    )
}

pub(super) struct Request {
    pub wire: Bytes,
    pub audit_text: String,
    pub estimated_output: u64,
    model: String,
    source_digest: [u8; 32],
}

impl Request {
    pub(super) fn receipt_payload(&self) -> Value {
        // Include every byte, even fields that deserialize to the same JSON value.
        json!({"model":self.model,"request_digest":hex::encode(self.source_digest)})
    }
}

pub(super) async fn prepare(
    _g: &Gateway,
    principal: &ModerationPrincipal,
    forwarding: Option<&str>,
    text: &str,
    bytes: &Bytes,
) -> Result<Request> {
    let parsed = request::parse(text).map_err(|e| invalid(&e))?;
    let source = &parsed.model;
    let (provider, routed) = {
        let rules = forwarding
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        (
            principal.provider.clone(),
            crate::groups::forwarded_model(&rules, source)
                .unwrap_or(source)
                .to_owned(),
        )
    };
    if routed != MODEL {
        return Err(invalid("model must be jev-latest"));
    }
    if provider != "typesafe" {
        return Err(platform_error());
    }
    let wire = if source == MODEL {
        bytes.clone()
    } else {
        // model_json is a RawValue slice of the original text.
        let start = parsed.model_json.as_ptr() as usize - text.as_ptr() as usize;
        let mut wire = Vec::with_capacity(bytes.len() + 12);
        wire.extend_from_slice(&bytes[..start]);
        wire.extend_from_slice(br#""jev-latest""#);
        wire.extend_from_slice(&bytes[start + parsed.model_json.len()..]);
        Bytes::from(wire)
    };
    Ok(Request {
        wire,
        audit_text: parsed.audit_text,
        estimated_output: parsed.estimated_output,
        model: parsed.model,
        source_digest: Sha256::digest(bytes).into(),
    })
}

fn count(v: &Value) -> u64 {
    let n = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => serde_json::from_str::<serde_json::Number>(s.trim())
            .ok()
            .and_then(|n| n.as_f64()),
        _ => None,
    };
    n.filter(|n| n.is_finite() && *n > 0.)
        .map_or(0, |n| n.min((1_u64 << 40) as f64).round() as u64)
}

pub(super) async fn finish(
    g: &Gateway,
    claim: &Claim,
    account: &super::super::Account,
    start: Instant,
    mut resp: reqwest::Response,
    client_key: &str,
) -> Result<Reply> {
    let status = resp.status();
    let code = status.as_u16();
    if !status.is_success() {
        let caller_error = matches!(code, 400 | 413 | 422);
        let error = Error::new(
            if caller_error { code } else { 502 },
            "upstream_error",
            "TypeSafe rejected the request",
        )
        .with_upstream_status(code);
        if caller_error {
            return Ok(Reply::Rejected(rejection::Rejection {
                error,
                switch: false,
                same_account: 0,
            }));
        }
        let (raw, complete) =
            Provider::read_body(&mut resp, 512 << 10, Duration::from_secs(30)).await;
        let mut rejection = rejection::classify(
            g,
            &resp,
            &raw,
            complete,
            account,
            client_key,
            rejection::Protocol::Responses(None),
        )
        .await?;
        rejection.error = error;
        return Ok(Reply::Rejected(rejection));
    }
    let trace = account.forwarded_request_id(resp.headers(), client_key);
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .filter(|v| {
            v.to_str().is_ok_and(|s| {
                !account.echoes_credential(s)
                    && !s.contains(client_key)
                    && s.parse::<mime::Mime>().is_ok_and(|m| {
                        m.type_() == mime::APPLICATION
                            && (m.subtype() == mime::JSON || m.suffix() == Some(mime::JSON))
                    })
            })
        })
        .cloned()
        .unwrap_or(header::HeaderValue::from_static("application/json"));
    let failure = || Error::new(502, "upstream_error", "TypeSafe upstream request failed");
    let bytes = tokio::time::timeout(
        Duration::from_secs(120),
        response::read_bounded(&mut resp, 4 << 20),
    )
    .await
    .map_err(|_| failure())?
    .map_err(|e| match e {
        response::ReadFailure::TooLarge => Error::new(
            502,
            "upstream_error",
            "TypeSafe response exceeds the gateway size limit",
        ),
        response::ReadFailure::Transport(_) => failure(),
    })?;
    let value: Map<String, Value> = serde_json::from_slice(&bytes).map_err(|_| failure())?;
    let public = crate::accounts::dispatch::public_response_body(&bytes, |s| {
        account.echoes_credential(s) || s.contains(client_key)
    });
    let usage = value.get("usage").unwrap_or(&Value::Null);
    let tokens = TextTokens {
        input: count(&usage["input_tokens"]),
        output: count(&usage["output_tokens"]),
        ..Default::default()
    };
    let mut observation = super::super::super::response_model::Observation::default();
    if let Some(model) = value.get("model").and_then(Value::as_str) {
        observation.openai(&json!({"model":model}), |s| {
            account.echoes_credential(s) || s.contains(client_key)
        });
    }
    let meter = paid::chat_meter(tokens, MODEL, observation, true);
    paid::persist(g, claim, meter, account, start, None, trace.as_deref()).await?;
    if !public {
        return Err(failure());
    }
    Ok(Reply::Accepted(
        (status, [(header::CONTENT_TYPE, content_type)], bytes).into_response(),
    ))
}
