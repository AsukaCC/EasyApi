use axum::http::HeaderMap;
use ipnet::IpNet;
use std::{net::IpAddr, str::FromStr, sync::Arc};

#[derive(Clone, Default)]
pub struct TrustedProxies(Arc<[IpNet]>);

pub(crate) fn contains(net: &IpNet, addr: IpAddr) -> bool {
    match (net, addr.to_canonical()) {
        (IpNet::V6(net), IpAddr::V4(v4)) if net.network().to_ipv4_mapped().is_some() => {
            net.contains(&v4.to_ipv6_mapped())
        }
        (net, ip) => net.contains(&ip),
    }
}

impl FromStr for TrustedProxies {
    type Err = anyhow::Error;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let mut nets = Vec::new();
        for rule in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let net = match rule.parse::<IpAddr>() {
                Ok(ip) => IpNet::from(ip.to_canonical()),
                Err(_) => rule.parse::<IpNet>()?,
            };
            nets.push(net);
        }
        Ok(Self(nets.into()))
    }
}

impl TrustedProxies {
    fn trusts(&self, addr: IpAddr) -> bool {
        self.0.iter().any(|net| contains(net, addr))
    }

    pub(crate) fn client_ip(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        if self.trusts(peer) {
            for name in ["x-forwarded-for", "x-real-ip"] {
                if let Some(value) = headers.get(name).and_then(|v| v.to_str().ok()) {
                    // Stop at the first untrusted hop when walking back from our peer.
                    let mut chain = value.rsplit(',').peekable();
                    while let Some(hop) = chain.next() {
                        let Ok(addr) = hop.trim().parse::<IpAddr>() else {
                            break;
                        };
                        if chain.peek().is_none() || !self.trusts(addr) {
                            return addr.to_canonical();
                        }
                    }
                }
            }
        }
        peer.to_canonical()
    }
}

// Order and private ranges follow GetClientIP in the pinned upstream.
pub(crate) fn forwarded_address(headers: &HeaderMap, custom: &[String]) -> Option<IpAddr> {
    let configured = custom
        .iter()
        .flat_map(|name| headers.get_all(name).iter())
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|item| item.trim().parse::<IpAddr>().ok());
    let single = ["cf-connecting-ip", "x-real-ip"]
        .into_iter()
        .filter_map(|name| headers.get(name)?.to_str().ok())
        .filter_map(address_with_optional_port);
    let forwarded = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .into_iter()
        .flat_map(|value| value.split(','))
        .filter_map(address_with_optional_port);
    let mut first_private = None;
    for addr in configured
        .chain(single)
        .chain(forwarded)
        .map(|ip| ip.to_canonical())
    {
        let private = match addr {
            IpAddr::V4(ip) => ip.is_private() || ip.is_loopback(),
            IpAddr::V6(ip) => ip.is_unique_local() || ip.is_loopback(),
        };
        if !private {
            return Some(addr);
        }
        first_private.get_or_insert(addr);
    }
    first_private
}

pub(crate) fn may_forward(headers: &HeaderMap) -> bool {
    headers.values().filter_map(|h| h.to_str().ok()).any(|v| {
        v.split(',')
            .any(|part| address_with_optional_port(part).is_some())
    })
}

fn address_with_optional_port(raw: &str) -> Option<IpAddr> {
    let raw = raw.trim();
    if let Ok(ip) = raw.parse() {
        return Some(ip);
    }
    let (host, port) = raw.rsplit_once(':')?;
    if port.contains(['[', ']']) {
        return None;
    }
    if let Some(host) = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        return host.parse().ok();
    }
    host.parse::<std::net::Ipv4Addr>().ok().map(IpAddr::V4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_headers_prefer_public_then_first_private() {
        let names = vec!["X-Cdn".to_string()];
        let mut headers = HeaderMap::new();
        headers.insert("x-cdn", "10.0.0.1, invalid".parse().unwrap());
        headers.insert("cf-connecting-ip", "127.0.0.1:80".parse().unwrap());
        assert_eq!(
            forwarded_address(&headers, &names),
            Some("10.0.0.1".parse().unwrap())
        );
        headers.insert("x-forwarded-for", "192.0.2.7:443".parse().unwrap());
        assert_eq!(
            forwarded_address(&headers, &names),
            Some("192.0.2.7".parse().unwrap())
        );
        headers.insert("x-real-ip", "[2001:db8::7]:443".parse().unwrap());
        assert_eq!(
            forwarded_address(&headers, &names),
            Some("2001:db8::7".parse().unwrap())
        );
    }

    #[test]
    fn proxy_networks_preserve_address_families() {
        let v4 = "192.0.2.7".parse().unwrap();
        let v6 = "2001:db8::7".parse().unwrap();
        let ipv6_only: TrustedProxies = "::/0".parse().unwrap();
        assert!(!ipv6_only.trusts(v4));
        assert!(ipv6_only.trusts(v6));
        let mapped: TrustedProxies = "::ffff:192.0.2.0/120".parse().unwrap();
        assert!(mapped.trusts(v4));
        assert!(!mapped.trusts(v6));
    }
}
