use super::oauth::{self, Owner, Rejection};
use crate::settings::codex_versions;

use crate::{
    Store,
    accounts::{Result, crypto},
};
use serde_json::Value;
use sqlx::SqliteConnection;

#[derive(Clone, Debug)]
pub(crate) enum ManifestError {
    Local(&'static str),
    Internal(&'static str),
    Retryable(&'static str),
    ApiStatus(reqwest::StatusCode),
    OAuthStatus(reqwest::StatusCode),
    Unauthorized(Rejection),
    Unsupported,
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(msg) | Self::Retryable(msg) | Self::Internal(msg) => f.write_str(msg),
            Self::Unsupported => {
                f.write_str("Codex manifest authentication mode is not implemented")
            }
            Self::Unauthorized(_) => {
                f.write_str("codex models manifest upstream error 401 Unauthorized")
            }
            Self::ApiStatus(status) | Self::OAuthStatus(status) => {
                write!(f, "codex models manifest upstream error {status}")
            }
        }
    }
}

impl ManifestError {
    pub(crate) fn retryable(&self) -> bool {
        match self {
            Self::Retryable(_) => true,
            Self::Local(_) | Self::Internal(_) | Self::Unsupported => false,
            Self::Unauthorized(_) => true,
            Self::OAuthStatus(status) => matches!(status.as_u16(), 429 | 500..=599),
            Self::ApiStatus(status) => matches!(status.as_u16(), 404 | 405 | 429 | 500..=599),
        }
    }

    fn transport(error: reqwest::Error, message: &'static str) -> Self {
        if error.is_builder() || error.is_redirect() {
            Self::Local(message)
        } else {
            Self::Retryable(message)
        }
    }
}

/// A request is built while group membership and the encrypted record share the same snapshot.
/// Network I/O only takes place after the caller releases the authorization transaction.
pub(crate) struct ManifestRequest {
    pub(super) url: reqwest::Url,
    pub(super) headers: reqwest::header::HeaderMap,
    pub(super) proxy: Option<reqwest::Url>,
    pub(super) owner: Option<Owner>,
    pub(super) allow_private: bool,
}

pub(crate) async fn manifest_request(
    db: &mut SqliteConnection,
    store: &Store,
    account: &str,
    version: &str,
) -> Result<std::result::Result<ManifestRequest, ManifestError>> {
    #[derive(sqlx::FromRow)]
    struct Source {
        id: String,
        account_type: String,
        proxy_id: Option<String>,
        envelope: Vec<u8>,
        credential_tag: Vec<u8>,
    }
    // A Spark shadow uses its own transport and the parent's authentication.
    let source: Option<Source> = sqlx::query_as(
        "SELECT owner.id, owner.account_type, a.proxy_id, d.envelope, d.credential_tag
         FROM managed_upstream_accounts a JOIN managed_upstream_accounts owner ON owner.id =
            coalesce(a.parent_account_id, a.id)
         JOIN upstream_account_data d ON d.account_id=owner.id
         WHERE a.id=? AND a.platform='openai' AND a.deleted_at IS NULL
           AND owner.deleted_at IS NULL AND owner.platform='openai'
           AND (a.parent_account_id IS NULL OR (a.account_type='oauth' AND owner.account_type='oauth' AND owner.parent_account_id IS NULL))"
    ).bind(account).fetch_optional(&mut *db).await?;
    let Some(source) = source else {
        return Ok(Err(ManifestError::Internal(
            "cannot resolve Codex credential account",
        )));
    };
    let fields = crypto::open(&store.1, &source.id, &source.envelope)?;
    let proxy = source.proxy_id;
    let proxy = match proxy {
        Some(id) => match crate::proxies::oauth_proxy_url(db, &store.1, &id).await {
            Ok(Some(url)) => Some(url),
            _ => return Ok(Err(ManifestError::Internal("invalid proxy configuration"))),
        },
        None => None,
    };
    let settings = codex_versions::read(db).await?;
    let (effective, _) = settings.effective();
    let version = if version.trim().is_empty() {
        effective
    } else {
        version.trim()
    };
    Ok(match source.account_type.as_str() {
        "apikey" => ManifestRequest::new(
            &fields.credentials,
            proxy,
            version,
            effective,
            &store.8.url_allowlist,
        )
        .map_err(ManifestError::Local),
        "oauth" => {
            let refreshable = fields
                .credentials
                .get("refresh_token")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty());
            let owner = Owner {
                id: source.id,
                tag: source.credential_tag,
                refreshable,
            };
            oauth::request(
                &fields.credentials,
                owner,
                proxy,
                version,
                effective,
                store.8.url_allowlist.allow_private_hosts,
            )
        }
        _ => Err(ManifestError::Unsupported),
    })
}

impl ManifestRequest {
    fn new(
        credentials: &serde_json::Map<String, Value>,
        proxy: Option<reqwest::Url>,
        version: &str,
        effective: &str,
        policy: &crate::gemini_config::UpstreamPolicy,
    ) -> std::result::Result<Self, &'static str> {
        use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue};
        let base = credentials
            .get("base_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if base.is_empty()
            || reqwest::Url::parse(base).ok().is_some_and(|u| {
                u.host_str()
                    .is_some_and(|host| host.trim_end_matches('.') == "api.openai.com")
            })
        {
            return Err("Codex models manifest requires a custom API key upstream base URL");
        }
        let key = credentials
            .get("api_key")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if key.is_empty() {
            return Err("account has no API key for the Codex models upstream");
        }
        let invalid = "invalid Codex models upstream base URL";
        if base.contains('#') {
            return Err(invalid);
        }
        let mut url = crate::accounts::models::openai_endpoint(
            policy.validated_base(base).ok_or(invalid)?,
            "/models",
        );
        let query: Vec<_> = url
            .query_pairs()
            .filter(|(k, _)| k != "client_version")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(query)
            .append_pair("client_version", version);
        let mut token = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| "invalid API key header")?;
        token.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, token);
        headers.extend(crate::accounts::header_overrides::effective(credentials));
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.remove(reqwest::header::IF_NONE_MATCH);
        headers.insert(
            "version",
            HeaderValue::from_str(codex_versions::accepted(version).unwrap_or(effective))
                .expect("validated ASCII version"),
        );
        Ok(Self {
            url,
            headers,
            proxy,
            owner: None,
            allow_private: policy.allow_private_hosts,
        })
    }

    pub(crate) fn is_oauth(&self) -> bool {
        self.owner.is_some()
    }

    pub(crate) async fn oauth_body(
        &self,
        store: &crate::Store,
    ) -> std::result::Result<Vec<u8>, ManifestError> {
        match self.fetch(store, None).await {
            Ok(Some((body, _))) => Ok(body),
            Ok(None) => Err(ManifestError::Local(
                "unexpected upstream 304 without cached manifest",
            )),
            Err(ManifestError::Unauthorized(reason)) => {
                self.owner
                    .as_ref()
                    .expect("OAuth request has a credential owner")
                    .reject(store, reason)
                    .await
                    .map_err(|_| {
                        ManifestError::Internal("unable to update account authentication status")
                    })?;
                Err(ManifestError::Unauthorized(reason))
            }
            Err(error) => Err(error),
        }
    }

    pub(in crate::accounts) fn same_source(&self, current: &Self) -> bool {
        self.owner == current.owner
            && self.url == current.url
            && self.headers == current.headers
            && self.proxy == current.proxy
    }

    pub(in crate::accounts) async fn record_rejection_on(
        &self,
        db: &mut SqliteConnection,
        store: &Store,
        error: &ManifestError,
    ) -> Result<()> {
        if let (Some(owner), ManifestError::Unauthorized(reason)) = (&self.owner, error) {
            owner.reject_on(db, store, *reason).await?;
        }
        Ok(())
    }

    pub(crate) fn cache_key(&self, account: &str) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        let mut add = |v: &[u8]| {
            digest.update((v.len() as u64).to_be_bytes());
            digest.update(v);
        };
        add(account.as_bytes());
        add(self.url.as_str().as_bytes());
        add(self.proxy.as_ref().map_or("", |p| p.as_str()).as_bytes());
        let mut names: Vec<_> = self.headers.keys().collect();
        names.sort_by_key(|name| name.as_str());
        for name in names {
            add(name.as_str().as_bytes());
            for value in self.headers.get_all(name) {
                add(value.as_bytes());
            }
        }
        digest.finalize().into()
    }

    pub(crate) async fn fetch(
        &self,
        store: &crate::Store,
        validator: Option<&reqwest::header::HeaderValue>,
    ) -> std::result::Result<Option<(Vec<u8>, Option<reqwest::header::HeaderValue>)>, ManifestError>
    {
        let mut received_unauthorized = false;
        tokio::time::timeout(std::time::Duration::from_secs(15), async {
            let mut builder = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none());
            if let Some(proxy) = &self.proxy {
                builder = builder.proxy(
                    reqwest::Proxy::all(proxy.clone())
                        .map_err(|_| ManifestError::Local("invalid proxy configuration"))?,
                );
            }
            let builder =
                crate::accounts::models::check_destination(builder, &self.url, self.allow_private)
                    .await
                    .map_err(|invalid| {
                        if matches!(
                            invalid,
                            crate::accounts::models::ClientError::InvalidDestination
                        ) {
                            ManifestError::Local("invalid Codex models upstream base URL")
                        } else {
                            ManifestError::Retryable("codex models manifest connection failed")
                        }
                    })?;
            let policy = &store.8.openai_http2;
            let client = policy
                .client(
                    builder,
                    true,
                    self.proxy
                        .as_ref()
                        .and_then(crate::proxies::ForwardProxy::http_key),
                )
                .map_err(|_| ManifestError::Local("invalid upstream client configuration"))?;
            let mut request = client
                .client
                .get(self.url.clone())
                .headers(self.headers.clone());
            if let Some(tag) = validator {
                request = request.header(reqwest::header::IF_NONE_MATCH, tag);
            }
            let mut response = client
                .send(store, request)
                .await
                .map_err(|e| ManifestError::transport(e, "codex models manifest request failed"))?;
            if response.status() == reqwest::StatusCode::NOT_MODIFIED {
                return Ok(None);
            }
            let etag = response.headers().get(reqwest::header::ETAG).cloned();
            if !response.status().is_success() {
                let status = response.status();
                if self.owner.is_some() {
                    if status == reqwest::StatusCode::UNAUTHORIZED {
                        received_unauthorized = true;
                        let mut prefix = Vec::new();
                        while prefix.len() < 2048 {
                            let Ok(Some(chunk)) = response.chunk().await else {
                                break;
                            };
                            prefix
                                .extend_from_slice(&chunk[..chunk.len().min(2048 - prefix.len())]);
                        }
                        return Err(ManifestError::Unauthorized(Rejection::classify(&prefix)));
                    }
                    return Err(ManifestError::OAuthStatus(status));
                }
                return Err(ManifestError::ApiStatus(status));
            }
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| {
                ManifestError::transport(e, "read codex models manifest response failed")
            })? {
                if chunk.len() > (8 << 20) - body.len() {
                    return Err(ManifestError::Retryable(
                        "codex models manifest exceeds the response size limit",
                    ));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(Some((body, etag)))
        })
        .await
        .map_err(|_| {
            if received_unauthorized {
                ManifestError::Unauthorized(Rejection::Expired)
            } else {
                ManifestError::Retryable("codex models manifest request timed out")
            }
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_and_custom_api_statuses_keep_their_distinct_retry_rules() {
        for (status, oauth, custom) in [
            (400, false, false),
            (401, true, false),
            (403, false, false),
            (404, false, true),
            (405, false, true),
            (429, true, true),
            (503, true, true),
        ] {
            let status = reqwest::StatusCode::from_u16(status).unwrap();
            let error = if status == reqwest::StatusCode::UNAUTHORIZED {
                ManifestError::Unauthorized(Rejection::Expired)
            } else {
                ManifestError::OAuthStatus(status)
            };
            assert_eq!(error.retryable(), oauth);
            assert_eq!(ManifestError::ApiStatus(status).retryable(), custom);
        }
    }
}
