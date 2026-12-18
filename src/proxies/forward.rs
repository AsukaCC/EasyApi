//! Account-selected proxy settings from the same database snapshot as the credentials.
mod public_image;
use super::{Error, Result, crypto, probe, repo};
use crate::auth::keys::Keys;
use base64::{Engine, engine::general_purpose::STANDARD};
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

pub(crate) struct ForwardProxy {
    pub id: String,
    pub display_name: String,
    pub route: reqwest::Proxy,
    pub tag: Vec<u8>,
    pub http_proxy_key: Option<crate::gemini_config::ProxyKey>,
    pub status: String,
    pinned_proxy: public_image::PinnedProxy,
    secrets: Zeroizing<Vec<String>>,
}

impl ForwardProxy {
    pub(crate) fn http_key(url: &reqwest::Url) -> Option<crate::gemini_config::ProxyKey> {
        matches!(url.scheme(), "http" | "https").then(|| {
            use sha2::{Digest, Sha256};
            Sha256::digest(url.as_str().as_bytes()).into()
        })
    }

    pub(crate) async fn load(db: &mut SqliteConnection, keys: &Keys, id: &str) -> Result<Self> {
        Self::load_with_relay(db, keys, id, None).await
    }

    pub(crate) async fn load_with_relay(
        db: &mut SqliteConnection,
        keys: &Keys,
        id: &str,
        relay: Option<&mut reqwest::Url>,
    ) -> Result<Self> {
        let (row, _, _) = repo::load(db, id).await?.into_edit_fields(keys)?;
        let url = probe::proxy_url(&row).ok_or(Error::Storage)?;
        let tag = crypto::probe_endpoint(keys, &row);
        let pinned_proxy = public_image::PinnedProxy::new(&url, &row.username, &row.password)
            .ok_or(Error::Storage)?;
        let mut secrets = Zeroizing::new(Vec::new());
        if let Some(endpoint) = relay {
            append_relay_proxy(endpoint, &row, &url, &mut secrets)?;
        }
        if !row.password.is_empty() {
            if !row.username.is_empty() {
                secrets.push(STANDARD.encode(format!("{}:{}", row.username, row.password)));
            }
            if let Some(encoded) = url.password().filter(|p| *p != row.password) {
                secrets.push(encoded.into());
            }
            secrets.push(row.password);
        }
        let http_proxy_key = Self::http_key(&url);
        let route = reqwest::Proxy::all(url).map_err(|_| Error::Storage)?;
        Ok(Self {
            id: id.to_owned(),
            display_name: if secrets.iter().any(|v| row.name.contains(v.as_str())) {
                "[redacted]".into()
            } else if row.name.trim().is_empty() {
                "proxy".into()
            } else {
                crate::monitor_sample(row.name.trim())
            },
            route,
            pinned_proxy,
            http_proxy_key,
            tag,
            status: row.status,
            secrets,
        })
    }

    pub(crate) fn longest_secret(&self) -> usize {
        self.secrets.iter().map(String::len).max().unwrap_or(0)
    }
    pub(crate) fn echoes_secret(&self, value: &str) -> bool {
        self.secrets.iter().any(|s| value.contains(s))
    }
}

// Match net/url.UserPassword and QueryEscape separately. A relay dials the
// account proxy itself, using its saved scheme and explicit port.
fn append_relay_proxy(
    endpoint: &mut reqwest::Url,
    row: &super::dto::Proxy,
    validated: &reqwest::Url,
    secrets: &mut Vec<String>,
) -> Result<()> {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const QUERY: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    const USER: &AsciiSet = &QUERY
        .remove(b'$')
        .remove(b'&')
        .remove(b'+')
        .remove(b',')
        .remove(b';')
        .remove(b'=');
    let mut address = Zeroizing::new(format!("{}://", row.protocol));
    if !row.username.is_empty() && !row.password.is_empty() {
        let password = utf8_percent_encode(&row.password, USER).to_string();
        secrets.push(utf8_percent_encode(&password, QUERY).to_string());
        address.push_str(&format!(
            "{}:{}@",
            utf8_percent_encode(&row.username, USER),
            password
        ));
        secrets.push(password);
    }
    address.push_str(validated.host_str().ok_or(Error::Storage)?);
    address.push(':');
    address.push_str(&row.port.to_string());
    *endpoint = reqwest::Url::parse(&format!(
        "{}&proxy={}",
        endpoint.as_str(),
        utf8_percent_encode(&address, QUERY)
    ))
    .map_err(|_| Error::Storage)?;
    Ok(())
}
