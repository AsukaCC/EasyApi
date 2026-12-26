#[cfg(feature = "legacy-postgres")]
mod legacy;
mod ownership;
use axum::http::{HeaderMap, header};
use reqwest::Url;

pub(in crate::auth) fn secure(h: &HeaderMap) -> bool {
    h.get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("https"))
}
pub(crate) fn callback_url(base: &str, h: &HeaderMap, suffix: &str) -> Option<String> {
    if let Ok(url) = Url::parse(base.trim())
        && matches!(url.scheme(), "http" | "https")
        && url.has_host()
    {
        let prefix = url.path().trim_end_matches('/');
        let suffix = if prefix.ends_with("/api/v1") {
            suffix.trim_start_matches("/api/v1")
        } else {
            suffix
        };
        return Some(format!(
            "{}{prefix}{suffix}",
            url.origin().ascii_serialization()
        ));
    }
    let host = h
        .get("x-forwarded-host")
        .or_else(|| h.get(header::HOST))
        .and_then(|v| v.to_str().ok())?;
    let authority = host.parse::<axum::http::uri::Authority>().ok()?;
    let scheme = if secure(h) { "https" } else { "http" };
    Some(format!("{scheme}://{authority}{suffix}"))
}
