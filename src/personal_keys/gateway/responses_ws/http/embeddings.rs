//! Non-streaming OpenAI Embeddings responses. The vector payload stays on the wire.
use super::{dispatch::Reply, *};
use serde::Deserialize;

pub(in crate::personal_keys::gateway::responses_ws) fn platform_error() -> Error {
    Error::new(
        404,
        "not_found_error",
        "Embeddings API is not supported for this platform",
    )
}

pub(super) struct Route {
    multiple: bool,
    forwarding: std::collections::BTreeMap<String, String>,
}

impl Route {
    pub(super) fn for_key(row: &usage::Record) -> Result<Self> {
        let platform = row.group_platform.as_deref().ok_or_else(platform_error)?;
        let multiple = row.bound_groups()?.len() > 1;
        let forwarding = row.forwarding_rules()?;
        if !multiple && forwarding.is_empty() && !matches!(platform, "openai") {
            return Err(platform_error());
        }
        Ok(Self {
            multiple,
            forwarding,
        })
    }

    pub(super) fn audit_model(
        &self,
        principal: &crate::personal_keys::gateway::ingress::ModerationPrincipal,
        requested: &str,
    ) -> Result<String> {
        let effective =
            crate::groups::forwarded_model(&self.forwarding, requested).unwrap_or(requested);
        if (self.multiple || !self.forwarding.is_empty()) && retired(effective) {
            return Err(Error::new(
                400,
                "model_retired",
                "Requested model has been retired",
            ));
        }
        if principal.provider != "openai" {
            return Err(platform_error());
        }
        Ok(effective.to_owned())
    }
}

#[derive(Deserialize, Default)]
struct Envelope {
    #[serde(default)]
    usage: Value,
}

pub(super) async fn finish(
    gateway: &Gateway,
    claim: &Claim,
    account: &super::super::Account,
    start: Instant,
    mut response: reqwest::Response,
    client_key: &str,
) -> Result<Reply> {
    let status = response.status();
    let mut headers = response_headers(
        response.headers(),
        &gateway.store.8.response_headers,
        account,
    );
    headers
        .entry(header::CONTENT_TYPE)
        .or_insert("application/json".parse().unwrap());
    let trace = account
        .forwarded_request_id(response.headers(), client_key)
        .or_else(|| {
            let id = response.headers().get("request-id")?.to_str().ok()?.trim();
            (!id.is_empty() && !id.contains(client_key) && !account.echoes_credential(id))
                .then(|| id[..id.floor_char_boundary(128)].to_owned())
        });
    let bytes = tokio::time::timeout(
        Duration::from_secs(120),
        response::read(&mut response, gateway.store.8.response_read_limit()),
    )
    .await
    .map_err(|_| upstream())??;
    let usage = serde_json::from_slice::<Envelope>(&bytes)
        .unwrap_or_default()
        .usage;
    let tokens = super::super::text_usage::embeddings(&usage).ok_or_else(upstream)?;
    let meter = paid::chat_meter(tokens, &account.model, Default::default(), true);
    paid::persist(
        gateway,
        claim,
        meter,
        account,
        start,
        None,
        trace.as_deref(),
    )
    .await?;
    Ok(Reply::Accepted((status, headers, bytes).into_response()))
}
