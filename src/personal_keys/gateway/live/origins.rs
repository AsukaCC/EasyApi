//! Host patterns for the two Live control routes, compiled when the router starts.
use axum::http::{HeaderMap, Uri, header, uri::Authority};
use regex::Regex;
use std::{fmt::Write as _, iter::Peekable, str::Chars, sync::Arc};

#[derive(Clone)]
pub(in super::super) struct Origins(Arc<[Regex]>);

impl Origins {
    pub(in super::super) fn new(configured: &[String]) -> Self {
        let mut patterns = Vec::new();
        for entry in configured
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            let uri;
            let host = if entry.contains("://") {
                let Ok(parsed) = entry.parse::<Uri>() else {
                    continue;
                };
                uri = parsed;
                let Some(host) = uri.authority() else {
                    continue;
                };
                if host.as_str().contains('@') {
                    continue;
                }
                host.as_str()
            } else {
                entry
            };
            // coder/websocket checks patterns in order. A malformed glob
            // terminates the search; an earlier match still grants access.
            let Some(pattern) = host_pattern(host) else {
                break;
            };
            patterns.push(pattern);
        }
        Self(patterns.into())
    }

    pub(super) fn allows(&self, headers: &HeaderMap) -> bool {
        let mut origins = headers.get_all(header::ORIGIN).iter();
        let Some(origin) = origins.next() else {
            return true;
        };
        if origins.next().is_some() {
            return false;
        }
        let Some((scheme, authority)) = origin.to_str().ok().and_then(|s| s.split_once("://"))
        else {
            return false;
        };
        if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
            || authority.contains(['@', '/', '?', '#', '\\'])
            || authority.parse::<Authority>().is_err()
        {
            return false;
        }
        if headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|h| h.eq_ignore_ascii_case(authority))
        {
            return true;
        }
        let host = authority.to_ascii_lowercase();
        self.0.iter().any(|p| p.is_match(&host))
    }
}

fn host_pattern(host: &str) -> Option<Regex> {
    let lower = host.to_lowercase();
    // Brackets in a configured IPv6 authority delimit the address itself.
    // Keep its literal host and explicit port comparison.
    if let Some((address, suffix)) = lower.strip_prefix('[').and_then(|s| s.split_once(']'))
        && address.parse::<std::net::Ipv6Addr>().is_ok()
        && (suffix.is_empty()
            || suffix
                .strip_prefix(':')
                .is_some_and(|s| s.parse::<u16>().is_ok()))
    {
        return Regex::new(&format!(r"\A{}\z", regex::escape(&lower))).ok();
    }
    let mut chars = lower.chars().peekable();
    let mut expr = String::from(r"\A");
    while let Some(c) = chars.next() {
        match c {
            '*' => expr.push_str("[^/]*"),
            '?' => expr.push_str("[^/]"),
            '[' => char_class(&mut chars, &mut expr)?,
            '\\' => expr.push_str(&regex::escape(&chars.next()?.to_string())),
            c => expr.push_str(&regex::escape(&c.to_string())),
        }
    }
    expr.push_str(r"\z");
    Regex::new(&expr).ok()
}

// path.Match permits a leading ^ for negation and backslash-escaped
// endpoints. Reverse ranges are syntactically valid and match no characters.
fn char_class(chars: &mut Peekable<Chars<'_>>, expr: &mut String) -> Option<()> {
    fn endpoint(chars: &mut Peekable<Chars<'_>>) -> Option<char> {
        match chars.next()? {
            '\\' => chars.next(),
            '-' | ']' => None,
            c => Some(c),
        }
    }
    let negated = chars.next_if_eq(&'^').is_some();
    let mut ranges = String::new();
    loop {
        let lo = endpoint(chars)?;
        let hi = if chars.next_if_eq(&'-').is_some() {
            endpoint(chars)?
        } else {
            lo
        };
        if lo <= hi {
            write!(ranges, r"\x{{{:x}}}-\x{{{:x}}}", lo as u32, hi as u32).ok()?;
        }
        if chars.next_if_eq(&']').is_some() {
            break;
        }
    }
    if ranges.is_empty() {
        // Origins cannot contain a slash.
        expr.push_str(if negated { "[^/]" } else { "/" });
    } else {
        expr.push('[');
        if negated {
            expr.push('^');
        }
        expr.push_str(&ranges);
        expr.push(']');
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn allows(patterns: &[&str], origin: &str) -> bool {
        let rules = Origins::new(&patterns.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("gateway.example.test"),
        );
        headers.insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
        rules.allows(&headers)
    }

    #[test]
    fn configured_hosts_match_classes_ports_and_escaped_literals() {
        let config = [
            r"Console[0-2][^a-c]?.Example.Test:8443",
            r"admin\.example.test",
        ];
        for (origin, expected) in [
            ("https://console1dz.example.test:8443", true),
            ("https://console3dz.example.test:8443", false),
            ("https://console1bz.example.test:8443", false),
            ("https://console1dz.example.test", false),
            ("https://ADMIN.example.test", true),
        ] {
            assert_eq!(allows(&config, origin), expected);
        }
    }

    #[test]
    fn malformed_pattern_ends_cross_origin_search_in_configured_order() {
        let config = [
            "ftp://[bad",
            "https://one.example.test",
            "[unfinished",
            "*.example.test",
        ];
        assert!(allows(&config, "https://one.example.test"));
        assert!(!allows(&config, "https://two.example.test"));
        assert!(allows(&config, "https://gateway.example.test"));
        assert!(allows(&["https://[::1]:8443"], "https://[::1]:8443"));
        assert!(!allows(&["https://[::1]:8443"], "https://[::1]"));
        assert!(allows(&["slot[z-a5].test"], "https://slot5.test"));
        assert!(!allows(&["slot[z-a].test"], "https://slot5.test"));
        assert!(allows(&["slot[^z-a].test"], "https://slot5.test"));
    }
}
