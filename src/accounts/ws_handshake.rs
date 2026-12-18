//! HTTP/1 WebSocket negotiation through the selected account's HTTP transport.
use axum::http::{HeaderMap, HeaderValue, header};
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};

pub(crate) fn contains_token(headers: &HeaderMap, name: header::HeaderName, token: &str) -> bool {
    headers
        .get_all(name)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .any(|s| s.trim().eq_ignore_ascii_case(token))
}

pub(crate) fn offer(headers: &mut HeaderMap) -> Result<String, &'static str> {
    let key = generate_key();
    let expected = derive_accept_key(key.as_bytes());
    headers.remove(header::CONTENT_TYPE);
    headers.remove(header::SEC_WEBSOCKET_EXTENSIONS);
    headers.remove(header::SEC_WEBSOCKET_PROTOCOL);
    headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    headers.insert(
        header::SEC_WEBSOCKET_VERSION,
        HeaderValue::from_static("13"),
    );
    headers.insert(
        header::SEC_WEBSOCKET_KEY,
        key.parse().map_err(|_| "Invalid WebSocket key")?,
    );
    Ok(expected)
}

pub(crate) fn accepted(headers: &HeaderMap, expected: &str) -> bool {
    contains_token(headers, header::UPGRADE, "websocket")
        && contains_token(headers, header::CONNECTION, "upgrade")
        && headers
            .get(header::SEC_WEBSOCKET_ACCEPT)
            .and_then(|v| v.to_str().ok())
            == Some(expected)
        && !headers.contains_key(header::SEC_WEBSOCKET_PROTOCOL)
        && !headers.contains_key(header::SEC_WEBSOCKET_EXTENSIONS)
}
