use super::{Error, Result};
use axum::http::Uri;
use percent_encoding::percent_decode_str;

pub(super) fn canonical(raw: &str, host: &str, referer: &str) -> Result<Option<String>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let invalid = |message| Error::Protected("INVALID_RETURN_URL", message);
    let absolute = || invalid("return_url must be an absolute http/https URL");
    let base = raw.split(['?', '#']).next().unwrap_or("");
    let url: Uri = base.parse().map_err(|_| absolute())?;
    let scheme = url.scheme_str().ok_or_else(absolute)?;
    let authority = url.authority().ok_or_else(absolute)?;
    if !matches!(scheme, "http" | "https") {
        return Err(invalid("return_url must use http or https"));
    }
    if authority.as_str().contains('@') {
        return Err(invalid("return_url must not contain user info"));
    }
    let name = authority.host();
    let plain = !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'));
    let ipv6 = name
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(|s| s.parse::<std::net::Ipv6Addr>().is_ok());
    if !plain && !ipv6 {
        return Err(invalid("return_url host is invalid"));
    }
    if percent_decode_str(url.path()).decode_utf8().as_deref() != Ok("/payment/result") {
        return Err(invalid(
            "return_url must target the canonical internal payment result page",
        ));
    }
    let origin = referer
        .trim()
        .split(['?', '#'])
        .next()
        .and_then(|s| s.parse::<Uri>().ok());
    let matches = |s: &str| authority.as_str().eq_ignore_ascii_case(s.trim());
    if !matches(host)
        && !origin
            .as_ref()
            .and_then(Uri::authority)
            .is_some_and(|a| matches(a.as_str()))
    {
        return Err(invalid(
            "return_url must use the same host as the current site or browser origin",
        ));
    }
    Ok(Some(format!("{scheme}://{authority}/payment/result")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_page_uses_browser_or_request_authority_and_drops_client_parameters() {
        let page = "https://shop.example:8443/payment/result";
        let referer = "https://SHOP.example:8443/payment";
        assert_eq!(
            canonical(&format!("{page}?from=page#view"), "api.example", referer)
                .ok()
                .flatten()
                .as_deref(),
            Some(page)
        );
        assert_eq!(
            canonical(page, "shop.example:8443", "")
                .ok()
                .flatten()
                .as_deref(),
            Some(page)
        );
        assert!(canonical(page, "shop.example", "").is_err());
        assert!(canonical("https://shop.example/orders", "shop.example", "").is_err());
        assert!(matches!(canonical(" ", "", ""), Ok(None)));
    }
}
