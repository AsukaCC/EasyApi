use axum::http::{HeaderMap, Uri, header};
use ipnet::IpNet;
use std::net::IpAddr;

pub(super) struct Policy {
    trust_proxy: bool,
    proxies: Vec<IpNet>,
    strict: bool,
    pub(super) total: usize,
    pub(super) per_ip: usize,
}

fn first<'a>(h: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let value = h.get(key)?.to_str().ok()?.split(',').next()?.trim();
    (!value.is_empty()).then_some(value)
}

impl Policy {
    pub(super) fn from_values(get: impl Fn(&str) -> Option<String>) -> Self {
        let limits = |name| get(name)?.trim().parse::<usize>().ok();
        let nets = get("OPS_WS_TRUSTED_PROXIES")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "127.0.0.0/8,::1/128".into());
        Self {
            total: limits("OPS_WS_MAX_CONNS").filter(|n| *n > 0).unwrap_or(100),
            per_ip: limits("OPS_WS_MAX_CONNS_PER_IP").unwrap_or(20),
            strict: get("OPS_WS_ORIGIN_POLICY")
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("strict")),
            trust_proxy: !get("OPS_WS_TRUST_PROXY")
                .is_some_and(|s| matches!(s.trim(), "0" | "f" | "F" | "false" | "False" | "FALSE")),
            proxies: nets
                .split(',')
                .filter_map(|s| {
                    let s = s.trim();
                    s.parse::<IpNet>().ok().or_else(|| {
                        s.parse::<IpAddr>()
                            .ok()
                            .map(|ip| IpNet::from(ip.to_canonical()))
                    })
                })
                .collect(),
        }
    }
    fn trusts(&self, peer: Option<IpAddr>) -> bool {
        self.trust_proxy
            && peer.is_some_and(|ip| {
                self.proxies
                    .iter()
                    .any(|net| crate::client_ip::contains(net, ip))
            })
    }
    pub(super) fn client(&self, h: &HeaderMap, peer: Option<IpAddr>) -> Option<IpAddr> {
        if self.trusts(peer)
            && let Some(ip) = first(h, "x-forwarded-for")
                .and_then(|s| s.trim_matches(['[', ']']).parse::<IpAddr>().ok())
        {
            return Some(ip.to_canonical());
        }
        peer.map(|ip| ip.to_canonical())
    }
    pub(super) fn origin_allowed(&self, h: &HeaderMap, peer: Option<IpAddr>) -> bool {
        let Some(value) = h.get(header::ORIGIN) else {
            return !self.strict;
        };
        let Ok(origin) = value.to_str() else {
            return false;
        };
        if origin.trim().is_empty() {
            return !self.strict;
        }
        let origin = origin.trim();
        let uri = if origin.starts_with("//") {
            format!("http:{origin}").parse::<Uri>()
        } else {
            origin.parse::<Uri>()
        };
        let Ok(uri) = uri else {
            return false;
        };
        let (Some(_), Some(origin_host)) = (uri.scheme(), uri.host()) else {
            return false;
        };
        let host = self
            .trusts(peer)
            .then(|| first(h, "x-forwarded-host"))
            .flatten()
            .or_else(|| h.get(header::HOST)?.to_str().ok());
        host.and_then(|s| s.trim().parse::<axum::http::uri::Authority>().ok())
            .is_some_and(|a| a.host().eq_ignore_ascii_case(origin_host))
    }
}
