//! Describe Composer images on the selected account before sending the raw Chat request.
use super::super::{Error, Gateway, dispatch, grok, response, upstream};
use crate::personal_keys::gateway::{
    Tariff, TextTokens,
    grok_composer::{self as receipts, MAX_OUTPUT, VISION, image},
    responses_ws::{Account, text_usage},
};
use serde_json::{Value, json};
use std::time::Duration;

fn description(value: &Value) -> String {
    value["output"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter(|p| {
            matches!(
                p["type"].as_str(),
                Some("text" | "output_text" | "input_text")
            )
        })
        .filter_map(|p| p["text"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

// The pinned Composer forwarder copies the two totals, aggregate cache creation and
// cache reads. Its image description is billed as text even if vision details are present.
fn probe_usage(raw: &Value) -> Result<TextTokens, Error> {
    if raw.is_null() {
        return Ok(TextTokens::default());
    }
    if !raw.is_object() {
        return Err(upstream());
    }
    let count = |v: &Value| -> Result<u64, Error> {
        if v.is_null() {
            Ok(0)
        } else {
            v.as_u64().ok_or_else(upstream)
        }
    };
    let totals = json!({
        "input_tokens":count(&raw["input_tokens"])?,
        "output_tokens":count(&raw["output_tokens"])?,
        "cached_tokens":count(&raw["input_tokens_details"]["cached_tokens"])?,
        "cache_creation_input_tokens":count(&raw["cache_creation_input_tokens"])?,
    });
    let limits = Tariff::responses(VISION)
        .and_then(Tariff::limits)
        .ok_or_else(upstream)?;
    text_usage::parse(&totals, limits, MAX_OUTPUT).ok_or_else(upstream)
}

struct Probe<'a> {
    g: &'a Gateway,
    receipt: &'a str,
    account: &'a Account,
    call: &'a dispatch::Call,
    client: &'a reqwest::Client,
    endpoint: reqwest::Url,
}

pub(in super::super) enum Failure {
    Rejected(super::super::rejection::Rejection),
    Other(Error),
}
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

impl Probe<'_> {
    async fn describe(
        &self,
        url: &str,
        index: i64,
    ) -> std::result::Result<(String, TextTokens), Failure> {
        let body = json!({"model":VISION,"stream":false,"store":false,"max_output_tokens":MAX_OUTPUT,
            "input":[{"type":"message","role":"user","content":[{"type":"input_text","text":format!("Describe image {index} in concise, factual text for a downstream coding/composer model. Include visible text, UI elements, diagrams, errors, and spatial relationships. Do not mention that you are an image analysis bridge.")},{"type":"input_image","image_url":url}]}]});
        let request = self
            .client
            .post(self.endpoint.clone())
            .headers(grok::headers(&self.call.headers, self.account, None))
            .body(serde_json::to_vec(&body).map_err(Error::from)?)
            .build()
            .map_err(|_| upstream())?;
        receipts::begin(&self.g.store, self.receipt, index).await?;
        let send = self.client.execute(request);
        let timeout = self.g.store.8.stream_timing.response_header_timeout;
        let mut resp = if timeout == 0 {
            send.await
        } else {
            tokio::time::timeout(Duration::from_secs(timeout), send)
                .await
                .map_err(|_| upstream())?
        }
        .map_err(|_| upstream())?;
        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            use crate::personal_keys::gateway::error_events::Provider;
            let (raw, complete) =
                Provider::read_body(&mut resp, 512 << 10, Duration::from_secs(30)).await;
            if !complete {
                return Err(upstream().into());
            }
            let rejection = crate::accounts::grok_quota::rejection::observe(
                &self.g.store,
                self.account,
                resp.headers(),
                status,
                &raw,
                &self.call.key,
                std::time::SystemTime::now().into(),
            )
            .await;
            let decision = super::super::rejection::classify(
                self.g,
                &resp,
                &raw,
                true,
                self.account,
                &self.call.key,
                super::super::rejection::Protocol::Responses(Some(&rejection)),
            )
            .await?;
            return Err(Failure::Rejected(decision));
        }
        if crate::accounts::grok_quota::passive::observe(
            &self.g.store,
            self.account,
            resp.headers(),
            status,
            &self.call.key,
        )
        .await
        .is_err()
        {
            self.g
                .store
                .log_warning("gateway.grok", "Grok quota observation could not be saved");
        }
        let bytes = tokio::time::timeout(
            Duration::from_secs(120),
            response::read(&mut resp, self.g.store.8.response_read_limit()),
        )
        .await
        .map_err(|_| upstream())??;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| upstream())?;
        let usage = probe_usage(&value["usage"])?;
        receipts::record(
            &self.g.store,
            self.receipt,
            index,
            !value["usage"].is_null(),
            usage,
        )
        .await?;
        let text = description(&value);
        if text.is_empty() {
            return Err(Failure::Rejected(super::super::rejection::Rejection {
                switch: false,
                same_account: 0,
                error: Error::new(502, "upstream_error", "Image description was empty"),
            }));
        }
        Ok((text, usage))
    }
}

pub(in super::super) async fn prepare(
    g: &Gateway,
    client: &reqwest::Client,
    receipt: &str,
    account: &mut Account,
    call: &dispatch::Call,
    bytes: &[u8],
) -> std::result::Result<(Vec<u8>, TextTokens), Failure> {
    let mut wire: Value = serde_json::from_slice(bytes).map_err(Error::from)?;
    let mut endpoint = account.destination.url.clone();
    let base = endpoint
        .path()
        .strip_suffix("/chat/completions")
        .ok_or_else(upstream)?;
    endpoint.set_path(&format!("{base}/responses"));
    let original_model = std::mem::replace(&mut account.model, VISION.into());
    let probes = Probe {
        g,
        receipt,
        account,
        call,
        client,
        endpoint,
    };
    let result = async {
        let mut total = TextTokens::default();
        let mut ordinal = 0;
        let mut description_bytes = 0usize;
        for message in wire["messages"].as_array_mut().ok_or_else(upstream)? {
            let Some(parts) = message["content"].as_array() else {
                continue;
            };
            if !parts.iter().any(|p| image(p).is_some()) {
                continue;
            }
            let mut texts = Vec::new();
            for part in parts {
                if let Some(url) = image(part) {
                    ordinal += 1;
                    let (text, usage) = probes.describe(url, ordinal).await?;
                    description_bytes = description_bytes
                        .checked_add(text.len())
                        .ok_or_else(upstream)?;
                    if description_bytes > g.store.8.max_body_size.unwrap_or(256 << 20) {
                        return Err(upstream().into());
                    }
                    total = total.checked_add(usage).ok_or_else(upstream)?;
                    texts.push(format!("Image {ordinal} description: {text}"));
                } else if part["type"].as_str().is_some_and(|s| {
                    matches!(
                        s.trim().to_ascii_lowercase().as_str(),
                        "text" | "input_text"
                    )
                }) && let Some(text) = part["text"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    texts.push(text.to_owned());
                }
            }
            message["content"] = texts.join("\n\n").into();
        }
        Ok((serde_json::to_vec(&wire).map_err(Error::from)?, total))
    }
    .await;
    account.model = original_model;
    result
}
