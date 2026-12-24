use super::*;

/// Construct a single provider attempt. Both OAuth transports share the same
/// account, credential recipient and proxy; only the fixed path can change.
pub(super) async fn prepare(
    g: &Gateway,
    account: &Account,
    call: &Call,
    observer: &Attempt,
    bridge: bool,
    receipt: &dispatch::Admission,
    requested_format: &mut String,
) -> Result<(super::super::count::Transport, reqwest::Request)> {
    let request = &call.request;
    let client_headers = &call.headers;
    let oauth = account.oauth.is_some() && !request.grok;
    if account.token.is_none() {
        return Err(unavailable());
    }
    let dest = &account.destination;
    let mut url = dest.url.clone();
    if bridge {
        url.set_path(crate::image_request::codex::RESPONSES);
    }
    let addresses = dest.addresses().await.map_err(|_| {
        observer.transport_failure(account);
        upstream_error()
    })?;
    let client = g.openai.dispatch.account_client(
        &account.id,
        account.proxy.as_ref(),
        &dest.url,
        addresses,
        (!request.grok).then_some(&g.store.8.openai_http2),
    )?;
    if oauth && bridge {
        let dispatch::Admission::Image(receipt) = receipt else {
            return Err(upstream_error());
        };
        let body = request.responses_body(&account.model).map_err(invalid)?;
        *requested_format = body["output_format"].as_str().unwrap_or("").to_owned();
        let (headers, bytes) = super::super::responses_ws::http::codex_image_request(
            account,
            client_headers,
            &call.key,
            &receipt.id,
            &url,
            body,
        )
        .await?;
        return client
            .client
            .post(url)
            .headers(headers)
            .body(bytes)
            .build()
            .map(|r| (client, r))
            .map_err(|_| upstream_error());
    }
    let wire = if request.grok {
        request.grok_wire(&account.model).map_err(invalid)?
    } else if oauth {
        let body = request.codex_body(&account.model).map_err(invalid)?;
        *requested_format = body["output_format"].as_str().unwrap_or("").to_owned();
        crate::image_request::WireBody {
            content_type: "application/json".into(),
            bytes: serde_json::to_vec(&body)?.into(),
        }
    } else {
        request.wire(&account.model).map_err(invalid)?
    };
    let mut headers = axum::http::HeaderMap::new();
    if request.grok {
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("application/json"),
        );
    } else {
        for name in [
            "accept",
            "accept-language",
            "openai-beta",
            "user-agent",
            "conversation_id",
            "session_id",
            "originator",
            "x-codex-beta-features",
            "x-codex-installation-id",
            "x-codex-turn-state",
            "x-codex-turn-metadata",
            "x-codex-window-id",
            "x-openai-internal-codex-responses-lite",
        ] {
            for value in client_headers.get_all(name) {
                headers.append(name, value.clone());
            }
        }
    }
    headers.insert(
        header::AUTHORIZATION,
        account.token.clone().ok_or_else(unavailable)?,
    );
    headers.insert(
        header::CONTENT_TYPE,
        wire.content_type.parse().map_err(|_| Error::storage())?,
    );
    headers.extend(account.overrides.clone());
    if oauth {
        headers.remove("openai-beta");
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static(if request.stream {
                "text/event-stream"
            } else {
                "application/json"
            }),
        );
    }
    client
        .client
        .post(url)
        .headers(headers)
        .body(wire.bytes)
        .build()
        .map(|r| (client, r))
        .map_err(|_| upstream_error())
}
