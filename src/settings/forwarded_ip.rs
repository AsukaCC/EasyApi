use super::{Changes, Error};
use crate::Store;
use axum::http::HeaderName;
use serde::Serialize;
use sqlx::SqliteConnection;

const TRUST: &str = "api_key_acl_trust_forwarded_ip";
const HEADERS: &str = "forwarded_client_ip_headers";

impl Store {
    pub const FORWARDED_IP_SETTINGS: [&'static str; 2] = [TRUST, HEADERS];
}

#[derive(Default, Serialize)]
pub(super) struct Settings {
    api_key_acl_trust_forwarded_ip: bool,
    forwarded_client_ip_headers: Vec<String>,
}

fn normalize(names: &[String]) -> Result<Vec<String>, Error> {
    let mut normalized = Vec::new();
    for raw in names {
        let name = HeaderName::from_bytes(raw.trim().as_bytes()).map_err(|_| {
            Error::AuthSource(
                "INVALID_FORWARDED_CLIENT_IP_HEADERS",
                "invalid HTTP header field name".into(),
                None,
            )
        })?;
        let mut capitalize = true;
        let canonical: String = name
            .as_str()
            .chars()
            .map(|ch| {
                let result = if capitalize {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                };
                capitalize = ch == '-';
                result
            })
            .collect();
        if !normalized.contains(&canonical) {
            if normalized.len() == 16 {
                return Err(Error::AuthSource(
                    "INVALID_FORWARDED_CLIENT_IP_HEADERS",
                    "forwarded client IP headers must contain at most 16 unique names".into(),
                    None,
                ));
            }
            normalized.push(canonical);
        }
    }
    Ok(normalized)
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let (trust, headers): (Option<String>,Option<String>) = sqlx::query_as(
        "SELECT (SELECT value FROM forwarded_ip_settings WHERE name=?),(SELECT value FROM forwarded_ip_settings WHERE name=?)"
    ).bind(TRUST).bind(HEADERS).fetch_one(db).await?;
    let Some(names) = serde_json::from_str::<Vec<String>>(headers.as_deref().unwrap_or("[]"))
        .ok()
        .and_then(|names| normalize(&names).ok())
    else {
        return Ok(Settings::default());
    };
    Ok(Settings {
        api_key_acl_trust_forwarded_ip: trust.as_deref() == Some("true"),
        forwarded_client_ip_headers: names,
    })
}

pub(crate) async fn reported_ip(
    db: &mut SqliteConnection,
    headers: &axum::http::HeaderMap,
    peer: Option<std::net::IpAddr>,
    proxies: Option<&crate::TrustedProxies>,
) -> Result<Option<std::net::IpAddr>, sqlx::Error> {
    let settings = read(db).await?;
    if settings.api_key_acl_trust_forwarded_ip
        && let Some(ip) =
            crate::client_ip::forwarded_address(headers, &settings.forwarded_client_ip_headers)
    {
        return Ok(Some(ip));
    }
    Ok(peer.map(|addr| proxies.map_or(addr.to_canonical(), |p| p.client_ip(addr, headers))))
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    changes: &Changes,
) -> Result<Vec<&'static str>, Error> {
    let enabled = changes
        .api_key_acl_trust_forwarded_ip
        .unwrap_or(before.api_key_acl_trust_forwarded_ip);
    let names = match &changes.forwarded_client_ip_headers {
        Some(names) => normalize(names)?,
        None => before.forwarded_client_ip_headers.clone(),
    };
    let serialized = serde_json::to_string(&names).map_err(|_| Error::Unavailable)?;
    sqlx::query("INSERT INTO forwarded_ip_settings(name,value) VALUES(?,?),(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
        .bind(TRUST).bind(enabled.to_string()).bind(HEADERS).bind(serialized).execute(db).await?;
    let mut fields = Vec::new();
    if enabled != before.api_key_acl_trust_forwarded_ip {
        fields.push(TRUST);
    }
    if names != before.forwarded_client_ip_headers {
        fields.push(HEADERS);
    }
    Ok(fields)
}
