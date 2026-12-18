use axum::http::{HeaderMap, HeaderValue, header};

pub(crate) fn request_headers(client: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (key, value) in client {
        if matches!(
            key.as_str(),
            "accept"
                | "x-stainless-retry-count"
                | "x-stainless-timeout"
                | "x-stainless-lang"
                | "x-stainless-package-version"
                | "x-stainless-os"
                | "x-stainless-arch"
                | "x-stainless-runtime"
                | "x-stainless-runtime-version"
                | "x-stainless-helper-method"
                | "x-stainless-timezone"
                | "anthropic-dangerous-direct-browser-access"
                | "anthropic-version"
                | "x-app"
                | "anthropic-beta"
                | "accept-language"
                | "sec-fetch-mode"
                | "user-agent"
                | "content-type"
                | "accept-encoding"
                | "x-claude-code-session-id"
                | "x-client-request-id"
        ) {
            out.append(key, value.clone());
        }
    }
    out
}

pub(crate) fn response_headers(
    upstream: &HeaderMap,
    config: &crate::gemini_config::ResponseHeaders,
) -> HeaderMap {
    let mut out = filtered_response_headers(upstream, config);
    if out
        .get(header::CONTENT_TYPE)
        .is_none_or(HeaderValue::is_empty)
    {
        let media_type = upstream
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| HeaderValue::from_str(s).ok())
            .unwrap_or_else(|| HeaderValue::from_static("application/json"));
        out.insert(header::CONTENT_TYPE, media_type);
    }
    out
}

pub(crate) fn filtered_response_headers(
    upstream: &HeaderMap,
    config: &crate::gemini_config::ResponseHeaders,
) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (key, value) in upstream {
        if matches!(
            key.as_str(),
            "connection" | "content-length" | "transfer-encoding"
        ) {
            continue;
        }
        let default = matches!(
            key.as_str(),
            "content-type"
                | "content-encoding"
                | "content-language"
                | "cache-control"
                | "etag"
                | "last-modified"
                | "expires"
                | "vary"
                | "date"
                | "x-request-id"
                | "x-ratelimit-limit-requests"
                | "x-ratelimit-limit-tokens"
                | "x-ratelimit-remaining-requests"
                | "x-ratelimit-remaining-tokens"
                | "x-ratelimit-reset-requests"
                | "x-ratelimit-reset-tokens"
                | "retry-after"
                | "location"
                | "www-authenticate"
        );
        if config.allows(key.as_str(), default) {
            out.append(key, value.clone());
        }
    }
    out
}

pub(crate) fn remove_private_headers(headers: &mut HeaderMap, is_private: impl Fn(&str) -> bool) {
    let private: Vec<_> = headers
        .iter()
        .filter(|(_, v)| is_private(&String::from_utf8_lossy(v.as_bytes())))
        .map(|(name, _)| name.clone())
        .collect();
    for name in private {
        headers.remove(name);
    }
}
