use super::{env_text, parse_switch};
use anyhow::Result;
use reqwest::Url;
use serde::Deserialize;

pub(crate) fn safe_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && !segment.bytes().all(|b| b == b'.')
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct UpstreamPolicy {
    enabled: bool,
    upstream_hosts: Vec<String>,
    pricing_hosts: Vec<String>,
    crs_hosts: Vec<String>,
    pub allow_private_hosts: bool,
    allow_insecure_http: bool,
}

impl Default for UpstreamPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            crs_hosts: Vec::new(),
            pricing_hosts: vec!["raw.githubusercontent.com".into()],
            allow_private_hosts: false,
            allow_insecure_http: false,
            upstream_hosts: [
                "api.openai.com",
                "api.anthropic.com",
                "api.kimi.com",
                "api.kimi.ai",
                "api.moonshot.ai",
                "api.moonshot.cn",
                "open.bigmodel.cn",
                "api.minimaxi.com",
                "api.minimax.io",
                "generativelanguage.googleapis.com",
                "cloudcode-pa.googleapis.com",
                "daily-cloudcode-pa.googleapis.com",
                "*.openai.azure.com",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        }
    }
}

impl UpstreamPolicy {
    pub(crate) fn apply_env(&mut self) -> Result<()> {
        for (key, field) in [
            ("SECURITY_URL_ALLOWLIST_ENABLED", &mut self.enabled),
            (
                "SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP",
                &mut self.allow_insecure_http,
            ),
            (
                "SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS",
                &mut self.allow_private_hosts,
            ),
        ] {
            if let Some(raw) = env_text(key) {
                *field = parse_switch(&raw, key)?;
            }
        }
        if let Ok(raw) = std::env::var("SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS") {
            self.upstream_hosts = raw.split(',').map(str::to_owned).collect();
        }
        if let Ok(raw) = std::env::var("SECURITY_URL_ALLOWLIST_PRICING_HOSTS") {
            self.pricing_hosts = raw.split(',').map(str::to_owned).collect();
        }
        if let Ok(raw) = std::env::var("SECURITY_URL_ALLOWLIST_CRS_HOSTS") {
            self.crs_hosts = raw.split(',').map(str::to_owned).collect();
        }
        Ok(())
    }

    pub(crate) fn crs_base(&self, raw: &str) -> Option<Url> {
        let url = self.validated_url(raw.trim(), &self.crs_hosts)?;
        (url.query().is_none() && url.fragment().is_none()).then_some(url)
    }

    pub(crate) fn validated_base(&self, raw: &str) -> Option<Url> {
        self.validated_url(raw, &self.upstream_hosts)
    }
    pub(crate) fn pricing_url(&self, raw: &str) -> Option<Url> {
        self.validated_url(raw, &self.pricing_hosts)
    }
    fn validated_url(&self, raw: &str, allowed: &[String]) -> Option<Url> {
        let url = Url::parse(raw).ok()?;
        if !(url.scheme() == "https" || url.scheme() == "http" && self.allow_insecure_http)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port() == Some(0)
        {
            return None;
        }
        let host = url.host_str()?.trim_matches(['[', ']']);
        if !self.allow_private_hosts
            && (host == "localhost"
                || host.ends_with(".localhost")
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| !crate::proxies::public_destination(ip)))
        {
            return None;
        }
        if self.enabled && !allowed.iter().any(|entry| matches_host(host, entry)) {
            return None;
        }
        Some(url)
    }
}

// Legacy allowlist entries may include a port. The pinned upstream matches
// the hostname, including the apex of a wildcard suffix.
fn matches_host(host: &str, entry: &str) -> bool {
    let entry = entry.trim().to_ascii_lowercase();
    let pattern = if let Some(rest) = entry.strip_prefix('[') {
        let Some((name, suffix)) = rest.split_once(']') else {
            return false;
        };
        if name.parse::<std::net::Ipv6Addr>().is_err()
            || !(suffix.is_empty() || suffix.strip_prefix(':').is_some_and(|s| !s.contains(':')))
        {
            return false;
        }
        name
    } else if let Some((name, port)) = entry.split_once(':')
        && !port.contains(':')
    {
        name
    } else {
        &entry
    };
    match pattern.strip_prefix("*.") {
        Some(suffix) => {
            !suffix.is_empty()
                && (host == suffix
                    || host
                        .strip_suffix(suffix)
                        .is_some_and(|prefix| prefix.ends_with('.')))
        }
        None => host == pattern,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_yaml_matches_host_port_and_wildcard_rules() {
        let policy: UpstreamPolicy = serde_yaml_ng::from_str(
            "upstream_hosts: ['*.example.test:8443', '[2001:db8::1]:443']\n",
        )
        .unwrap();
        for raw in [
            "https://example.test/v1",
            "https://service.example.test:443/path",
            "https://[2001:db8::1]/",
        ] {
            assert!(policy.validated_base(raw).is_some());
        }
        for raw in [
            "http://example.test",
            "https://otherexample.test",
            "https://invalid.test",
            "https://user@example.test",
        ] {
            assert!(policy.validated_base(raw).is_none());
        }
        let disabled: UpstreamPolicy = serde_yaml_ng::from_str("enabled: false\n").unwrap();
        assert!(
            disabled
                .validated_base("https://other.example.test")
                .is_some()
        );
        assert!(disabled.validated_base("https://127.0.0.1").is_none());
        assert!(
            disabled
                .validated_base("http://other.example.test")
                .is_none()
        );
    }
}
