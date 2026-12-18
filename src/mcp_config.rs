use anyhow::{Result, anyhow, ensure};
use axum::http::uri::Authority;
use std::{net::IpAddr, str::FromStr};

pub(crate) const DISABLED: &str = "MCP is disabled; set MCP_PUBLIC_URL to enable it";
const RESOURCE_PATH: &str = "/api/v1/mcp";

#[derive(Clone)]
pub struct FrontendUrl(String);

pub(crate) fn valid_panel_frontend_url(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || authority.is_empty()
        || authority.contains('\\')
        || value.bytes().any(|b| b.is_ascii_control())
        || value
            .split_once('#')
            .is_some_and(|(_, fragment)| !fragment.is_empty())
    {
        return false;
    }
    // net/url parses escapes in the path and userinfo but leaves RawQuery untouched.
    let path_and_authority = rest.split(['?', '#']).next().unwrap_or_default().as_bytes();
    for (i, byte) in path_and_authority.iter().enumerate() {
        if *byte == b'%'
            && !path_and_authority
                .get(i + 1..i + 3)
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
        {
            return false;
        }
    }
    reqwest::Url::parse(value).is_ok_and(|url| url.host().is_some())
}

impl FrontendUrl {
    pub fn from_config(raw: &str) -> Result<Option<Self>> {
        let value = raw.trim();
        if value.is_empty() {
            return Ok(None);
        }
        let url = reqwest::Url::parse(value).map_err(|_| anyhow!("invalid SERVER_FRONTEND_URL"))?;
        let authority = value
            .split_once("://")
            .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.host().is_some()
                && authority.is_some_and(|a| !a.is_empty() && !a.contains('@'))
                && !value.bytes().any(|b| b.is_ascii_control())
                && url.query().is_none()
                && url.fragment().is_none_or(str::is_empty),
            "invalid SERVER_FRONTEND_URL"
        );
        Ok(Some(Self(value.into())))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

pub(crate) fn consent_endpoint(frontend: &str) -> Option<String> {
    if frontend.contains(['?', '#']) || frontend.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    let (scheme, rest) = frontend.split_once("://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    McpResource::parse(&format!("{scheme}://{authority}{RESOURCE_PATH}")).ok()??;
    // Go clears RawPath before appending the SPA route, so escaped slashes
    // become separators and other bytes use net/url's whole-path escaping.
    let mut decoded = Vec::new();
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let hi = (bytes.next()? as char).to_digit(16)?;
            let lo = (bytes.next()? as char).to_digit(16)?;
            (hi * 16 + lo) as u8
        } else {
            b
        });
    }
    while decoded.last() == Some(&b'/') {
        decoded.pop();
    }
    let mut url = format!("{}://{authority}", scheme.to_ascii_lowercase());
    if !decoded.is_empty() {
        url.push('/');
        for b in decoded {
            if b.is_ascii_alphanumeric() || b"-._~$&+,/:;=@".contains(&b) {
                url.push(b as char);
            } else {
                use std::fmt::Write;
                write!(url, "%{b:02X}").ok()?;
            }
        }
    }
    url.push_str("/oauth/mcp/authorize");
    Some(url)
}

#[derive(Clone)]
pub struct McpResource(String);

impl McpResource {
    pub fn parse(value: &str) -> Result<Option<Self>> {
        let raw = value.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        let (scheme, rest) = raw
            .split_once("://")
            .ok_or_else(|| anyhow!("invalid MCP_PUBLIC_URL scheme"))?;
        let authority = rest
            .strip_suffix(RESOURCE_PATH)
            .ok_or_else(|| anyhow!("invalid MCP_PUBLIC_URL path"))?;
        ensure!(
            !authority.contains(['@', '*', '%', '/', '?', '#', '\\']),
            "invalid MCP_PUBLIC_URL authority"
        );
        let parsed = Authority::from_str(authority)
            .map_err(|_| anyhow!("invalid MCP_PUBLIC_URL authority"))?;
        let host = parsed.host();
        ensure!(!host.is_empty(), "invalid MCP_PUBLIC_URL host");
        let port = &authority[host.len()..];
        if !port.is_empty() && port != ":" {
            ensure!(
                port.strip_prefix(':')
                    .is_some_and(|p| p.bytes().all(|c| c.is_ascii_digit())
                        && p.parse::<u16>().is_ok_and(|n| n > 0)),
                "invalid MCP_PUBLIC_URL port"
            );
        }
        let ip = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>();
        let loopback = host.eq_ignore_ascii_case("localhost")
            || ip.is_ok_and(|addr| addr.to_canonical().is_loopback());
        ensure!(
            scheme.eq_ignore_ascii_case("https")
                || (loopback && scheme.eq_ignore_ascii_case("http")),
            "MCP_PUBLIC_URL requires HTTPS except on loopback"
        );
        Ok(Some(Self(format!(
            "{}://{}{RESOURCE_PATH}",
            scheme.to_ascii_lowercase(),
            authority.to_ascii_lowercase()
        ))))
    }

    pub(crate) fn url(&self) -> &str {
        &self.0
    }

    pub(crate) fn issuer(&self) -> &str {
        &self.0[..self.0.len() - RESOURCE_PATH.len()]
    }
}
