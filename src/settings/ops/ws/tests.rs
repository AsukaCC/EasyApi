use super::*;
use axum::http::{HeaderMap, header};

#[test]
fn browser_credentials_are_recognized_only_during_upgrade() {
    let mut h = HeaderMap::new();
    h.insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        "easysub2api-admin, jwt.fixture".parse().unwrap(),
    );
    assert!(browser_jwt(&h).is_none());
    h.insert(header::UPGRADE, "websocket".parse().unwrap());
    h.insert(header::CONNECTION, "keep-alive, Upgrade".parse().unwrap());
    assert_eq!(browser_jwt(&h), Some("fixture"));
    h.insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        "jwt., sub2api-admin".parse().unwrap(),
    );
    assert!(browser_jwt(&h).is_none());
}

#[test]
fn origin_and_peer_use_forwarded_headers_only_for_configured_proxies() {
    let policy = policy::Policy::from_values(|_| None);
    let mut h = HeaderMap::new();
    h.insert(header::HOST, "localhost:8080".parse().unwrap());
    h.insert(
        header::ORIGIN,
        "https://panel.example.test".parse().unwrap(),
    );
    h.insert(
        "x-forwarded-host",
        "panel.example.test:443, internal".parse().unwrap(),
    );
    h.insert(
        "x-forwarded-for",
        "[2001:db8::9], 127.0.0.1".parse().unwrap(),
    );
    let local = "127.0.0.1".parse().unwrap();
    let outside = "192.0.2.9".parse().unwrap();
    assert!(policy.origin_allowed(&h, Some(local)));
    assert!(!policy.origin_allowed(&h, Some(outside)));
    assert_eq!(policy.client(&h, Some(local)), "2001:db8::9".parse().ok());
    assert_eq!(policy.client(&h, Some(outside)), Some(outside));
    h.remove(header::ORIGIN);
    assert!(policy.origin_allowed(&h, Some(outside)));
    let strict = policy::Policy::from_values(|name| {
        (name == "OPS_WS_ORIGIN_POLICY").then(|| "strict".into())
    });
    assert!(!strict.origin_allowed(&h, Some(local)));
}

#[test]
fn capacity_is_released_on_every_drop() {
    let policy = policy::Policy::from_values(|name| match name {
        "OPS_WS_MAX_CONNS" => Some("2".into()),
        "OPS_WS_MAX_CONNS_PER_IP" => Some("1".into()),
        _ => None,
    });
    let hub = Arc::new(cache::Hub::new(policy));
    let a = Some("192.0.2.1".parse().unwrap());
    let b = Some("192.0.2.2".parse().unwrap());
    let first = hub.reserve(a).unwrap();
    assert!(hub.reserve(a).is_none());
    let second = hub.reserve(b).unwrap();
    assert!(hub.reserve(None).is_none());
    drop(first);
    let third = hub.reserve(a).unwrap();
    drop((second, third));
    assert!(hub.reserve(None).is_some());
}
