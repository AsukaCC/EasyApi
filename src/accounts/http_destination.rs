use super::models;
use reqwest::Url;
use std::net::SocketAddr;

pub(super) fn escaped_path(url: &Url) -> String {
    // net/url exposes the decoded Path, then re-escapes it when RawPath is cleared.
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, percent_encode};
    const PATH: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~')
        .remove(b'$')
        .remove(b'&')
        .remove(b'+')
        .remove(b',')
        .remove(b'/')
        .remove(b':')
        .remove(b';')
        .remove(b'=')
        .remove(b'@');
    let decoded: Vec<_> = percent_decode_str(url.path()).collect();
    percent_encode(&decoded, PATH).to_string()
}

pub(crate) struct Destination {
    pub url: Url,
    check_address: bool,
    query_secrets: zeroize::Zeroizing<Vec<String>>,
}

impl Destination {
    pub(in crate::accounts) fn new(base: &Url, url: Url, check_address: bool) -> Self {
        let mut query_secrets = zeroize::Zeroizing::new(Vec::new());
        let fields = base
            .query()
            .unwrap_or("")
            .split('&')
            .filter(|f| !f.is_empty());
        for ((key, value), field) in base.query_pairs().zip(fields) {
            if !value.is_empty()
                && matches!(
                    key.to_ascii_lowercase().as_str(),
                    "key"
                        | "api_key"
                        | "api-key"
                        | "apikey"
                        | "token"
                        | "access_token"
                        | "refresh_token"
                        | "client_secret"
                        | "sig"
                        | "signature"
                        | "x-amz-signature"
                )
            {
                if let Some((_, encoded)) = field.split_once('=')
                    && encoded != value
                {
                    query_secrets.push(encoded.to_owned());
                }
                query_secrets.push(value.into_owned());
            }
        }
        Self {
            query_secrets,
            url,
            check_address,
        }
    }

    pub(crate) fn public_image(url: Url) -> Self {
        Self {
            url,
            check_address: true,
            query_secrets: Default::default(),
        }
    }

    pub(crate) fn longest_query_secret(&self) -> usize {
        self.query_secrets
            .iter()
            .map(String::len)
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn echoes_secret(&self, text: &str) -> bool {
        self.query_secrets.iter().any(|s| text.contains(s))
    }

    // Resolve only after admission has committed. A changed DNS result must
    // select a client with fresh address overrides before sending credentials.
    pub(crate) async fn addresses(&self) -> Result<Vec<SocketAddr>, ()> {
        if self.check_address {
            models::destination_addresses(&self.url)
                .await
                .map_err(|_| ())
        } else {
            Ok(Vec::new())
        }
    }
}
