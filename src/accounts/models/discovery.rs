use super::{ModelAccount, PrivateFields, Result, cache, crypto, retired};
use crate::{Store, proxies};
use reqwest::{
    Url,
    header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    sync::{LazyLock, Mutex},
    time::{Duration, SystemTime},
};
use tokio::sync::watch;

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct LoadKey {
    account: String,
    hash: String,
    proxy: Option<String>,
}
type LoadResult = watch::Receiver<Option<Result<()>>>;
#[derive(Default)]
pub(crate) struct CatalogLoads {
    loads: Mutex<BTreeMap<LoadKey, LoadResult>>,
    pub(super) fingerprint_locks: Mutex<BTreeMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    pub(super) registry: super::registry::Registry,
}

pub(in crate::accounts) fn model_list_limit() -> usize {
    env::var("GATEWAY_MODELS_LIST_READ_MAX_BYTES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(8 * 1024 * 1024)
}

pub(super) async fn load(
    store: &Store,
    id: &str,
    hash: String,
    proxy: Option<String>,
    direct: bool,
) -> Result<()> {
    let key = LoadKey {
        account: id.into(),
        hash,
        proxy,
    };
    let mut result = {
        let mut loads = store.4.loads.lock().expect("catalog loads");
        if let Some(existing) = loads.get(&key) {
            existing.clone()
        } else {
            let (sender, receiver) = watch::channel(None);
            loads.insert(key.clone(), receiver.clone());
            let store = store.clone();
            // A client closing the picker only drops its own receiver.
            tokio::spawn(async move {
                let result = tokio::time::timeout(
                    Duration::from_secs(20),
                    load_current(&store, &key, direct),
                )
                .await
                .unwrap_or(Ok(()));
                let mut loads = store.4.loads.lock().expect("catalog loads");
                loads.remove(&key);
                sender.send_replace(Some(result));
            });
            receiver
        }
    };
    let done = result
        .wait_for(Option::is_some)
        .await
        .map_err(|_| super::Error::Storage)?;
    done.as_ref().expect("completed load").clone()
}

async fn load_current(store: &Store, key: &LoadKey, direct: bool) -> Result<()> {
    let row = ModelAccount::load(&mut *store.0.acquire().await?, &key.account).await?;
    let mut private = crypto::open(&store.1, &key.account, &row.envelope)?;
    if row.platform == "openai"
        && matches!(row.kind.as_str(), "apikey" | "upstream")
        && row.proxy_id == key.proxy
        && cache::config_hash(&row.platform, &row.kind, &private.credentials).as_ref()
            == Some(&key.hash)
        && cache::openai_picker(
            &private,
            &row.kind,
            direct,
            false,
            &super::DEFAULTS["openai"],
        )
        .is_none()
    {
        refresh(store, &key.account, &row, &mut private, direct).await?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Provider<'a> {
    OpenAI(&'a str),
    Antigravity,
    Gemini,
    Anthropic,
}
impl<'a> Provider<'a> {
    pub(super) fn for_sync(platform: &'a str, kind: &str) -> Option<Self> {
        match (platform, kind) {
            (p, _) if crate::accounts::cn_protocol::is_cn_provider(p) || p == "opencode_go" => {
                Some(Self::OpenAI(p))
            }
            ("openai", "apikey" | "upstream") => Some(Self::OpenAI(platform)),
            ("antigravity", _) => Some(Self::Antigravity),
            ("anthropic", "apikey" | "upstream" | "oauth" | "setup-token") => Some(Self::Anthropic),
            ("gemini", "apikey" | "oauth") => Some(Self::Gemini),
            _ => None,
        }
    }
}
pub(super) fn gemini_code_assist(credentials: &Map<String, Value>) -> bool {
    let text = |key: &str| {
        credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    match text("oauth_type") {
        "" => !text("project_id").is_empty(),
        mode => mode == "code_assist",
    }
}

pub(super) const CODE_ASSIST_UNSUPPORTED: &str =
    "Gemini Code Assist OAuth accounts do not expose the AI Studio model list endpoint";

impl Provider<'_> {
    fn invalid_base(self) -> &'static str {
        match self {
            Self::OpenAI(_) => "Invalid OpenAI base URL",
            Self::Anthropic => "Invalid Anthropic base URL",
            Self::Gemini => "Invalid Gemini base URL",
            Self::Antigravity => "Invalid Antigravity gateway base URL",
        }
    }

    pub(super) fn endpoint(
        self,
        policy: &crate::gemini_config::UpstreamPolicy,
        credentials: &Map<String, Value>,
        kind: &str,
    ) -> std::result::Result<Url, &'static str> {
        let base = self.base(policy, credentials, kind)?;
        finish_endpoint(self, base).ok_or(self.invalid_base())
    }

    // This URL identifies a provider in the registry. It is never a request destination.
    pub(super) fn registry_base(
        platform: &str,
        kind: &str,
        credentials: &Map<String, Value>,
        policy: &crate::gemini_config::UpstreamPolicy,
    ) -> Option<Url> {
        let configured = credentials
            .get("base_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        match (platform, kind) {
            ("opencode_go", _) => Url::parse(configured).ok(),
            ("openai", "oauth") => Url::parse("https://api.openai.com").ok(),
            ("anthropic", k) if k != "apikey" => Url::parse("https://api.anthropic.com").ok(),
            ("antigravity", "apikey") => {
                Url::parse(&format!("{}/antigravity", configured.trim_end_matches('/'))).ok()
            }
            _ => Provider::for_sync(platform, kind)?
                .base(policy, credentials, kind)
                .ok(),
        }
    }

    fn base(
        self,
        policy: &crate::gemini_config::UpstreamPolicy,
        credentials: &Map<String, Value>,
        kind: &str,
    ) -> std::result::Result<Url, &'static str> {
        let text = |key: &str| {
            credentials
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
        };
        let configured = text("base_url");
        let mount;
        let raw = match self {
            Self::Antigravity => {
                if text("api_key").is_empty() {
                    return Err("No Antigravity API key is available");
                }
                let base = configured.trim_end_matches('/');
                if base.is_empty() {
                    return Err("No Antigravity compatible gateway base URL is configured");
                }
                let url = Url::parse(base).map_err(|_| self.invalid_base())?;
                if matches!(
                    url.host_str().map(|h| h.trim_end_matches('.')),
                    Some(
                        "cloudcode-pa.googleapis.com"
                            | "daily-cloudcode-pa.googleapis.com"
                            | "daily-cloudcode-pa.sandbox.googleapis.com"
                    )
                ) {
                    return Err(
                        "Antigravity API key model sync requires a compatible gateway base URL",
                    );
                }
                if base.to_ascii_lowercase().ends_with("/antigravity") {
                    base
                } else {
                    mount = format!("{base}/antigravity");
                    &mount
                }
            }
            Self::OpenAI("opencode_go") => {
                crate::accounts::opencode::Protocol::Chat.base(credentials)
            }
            Self::OpenAI(platform)
                if crate::accounts::cn_protocol::is_cn_provider(platform)
                    && (configured.is_empty() || text("api_protocol") == "anthropic") =>
            {
                crate::accounts::cn_protocol::openai_default(
                    platform,
                    text("account_mode") == "coding",
                )
                .ok_or(self.invalid_base())?
            }
            Self::Anthropic if matches!(kind, "oauth" | "setup-token") => {
                "https://api.anthropic.com"
            }
            _ if !configured.is_empty() => configured,
            Self::OpenAI(_) => "https://api.openai.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Anthropic => "https://api.anthropic.com",
        };
        policy.validated_base(raw).ok_or(self.invalid_base())
    }
}

pub(crate) enum ClientError {
    InvalidDestination,
    Unavailable,
}

pub(in crate::accounts) async fn model_client(
    store: &Store,
    proxy_id: Option<&str>,
    url: &Url,
) -> std::result::Result<reqwest::ClientBuilder, ClientError> {
    let builder = proxies::account_client(store, proxy_id)
        .await
        .ok_or(ClientError::Unavailable)?;
    check_destination(builder, url, store.8.url_allowlist.allow_private_hosts).await
}

pub(crate) async fn check_destination(
    mut builder: reqwest::ClientBuilder,
    url: &Url,
    allow_private: bool,
) -> std::result::Result<reqwest::ClientBuilder, ClientError> {
    if allow_private {
        return Ok(builder);
    }
    let addrs = destination_addresses(url).await?;
    if !addrs.is_empty() {
        builder = builder.resolve_to_addrs(
            url.host_str()
                .ok_or(ClientError::InvalidDestination)?
                .trim_matches(['[', ']']),
            &addrs,
        );
    }
    Ok(builder)
}

pub(in crate::accounts) async fn destination_addresses(
    url: &Url,
) -> std::result::Result<Vec<std::net::SocketAddr>, ClientError> {
    let host = url
        .host_str()
        .ok_or(ClientError::InvalidDestination)?
        .trim_matches(['[', ']']);
    if host == "localhost" || host.ends_with(".localhost") {
        return Err(ClientError::InvalidDestination);
    }
    let port = url
        .port_or_known_default()
        .ok_or(ClientError::InvalidDestination)?;
    let addrs = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| ClientError::Unavailable)?
    .map_err(|_| ClientError::Unavailable)?
    .collect::<Vec<_>>();
    if addrs.is_empty() || addrs.iter().any(|a| !proxies::public_destination(a.ip())) {
        return Err(ClientError::InvalidDestination);
    }
    Ok(addrs)
}

fn finish_endpoint(provider: Provider<'_>, url: Url) -> Option<Url> {
    if matches!(provider, Provider::Anthropic | Provider::Antigravity) {
        let base = url.as_str().trim_end_matches('/');
        let suffix = if base.ends_with("/v1/models") {
            ""
        } else if base.ends_with("/v1") {
            "/models"
        } else {
            "/v1/models"
        };
        return Url::parse(&format!("{base}{suffix}")).ok();
    }
    if provider == Provider::Gemini {
        // The pinned Gemini builder appends to the normalized base string.
        let base = url.as_str().trim_end_matches('/');
        let suffix = if base.ends_with("/v1beta/models") {
            ""
        } else if base.ends_with("/v1beta") {
            "/models"
        } else {
            "/v1beta/models"
        };
        return Url::parse(&format!("{base}{suffix}")).ok();
    }
    Some(openai_endpoint(url, "/models"))
}

pub(in crate::accounts) fn openai_endpoint(mut url: Url, relative: &str) -> Url {
    let canonical = crate::accounts::http_destination::escaped_path(&url);
    let path = canonical.trim_end_matches('/');
    let segment = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    static VERSION: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^v[0-9]+(?:$|\.[0-9]+$|alpha|beta|preview)").unwrap());
    let path = if path.ends_with(relative) {
        path.to_owned()
    } else if VERSION.is_match(&segment) {
        format!("{path}{relative}")
    } else {
        format!("{path}/v1{relative}")
    };
    url.set_path(&path);
    url.set_fragment(None);
    url
}

fn headers(
    provider: Provider<'_>,
    private: &PrivateFields,
    kind: &str,
    url: &Url,
) -> Option<HeaderMap> {
    let credentials = &private.credentials;
    let oauth = provider == Provider::Anthropic && matches!(kind, "oauth" | "setup-token")
        || provider == Provider::Gemini && kind == "oauth";
    let key = credentials
        .get(if oauth { "access_token" } else { "api_key" })?
        .as_str()?
        .trim();
    if key.is_empty() {
        return None;
    }
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    if provider == Provider::Gemini && oauth {
        let mut value = HeaderValue::from_str(&format!("Bearer {key}")).ok()?;
        value.set_sensitive(true);
        headers.insert(AUTHORIZATION, value);
        return Some(headers);
    }
    if matches!(provider, Provider::Antigravity | Provider::Gemini) {
        let name = if provider == Provider::Gemini {
            "x-goog-api-key"
        } else {
            "x-api-key"
        };
        let mut value = HeaderValue::from_str(key).ok()?;
        value.set_sensitive(true);
        headers.insert(name, value);
        return Some(headers);
    }
    if provider == Provider::Anthropic {
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        let beta = if oauth {
            "claude-code-20250219,oauth-2025-04-20,interleaved-thinking-2025-05-14,fine-grained-tool-streaming-2025-05-14"
        } else {
            "claude-code-20250219,interleaved-thinking-2025-05-14,fine-grained-tool-streaming-2025-05-14"
        };
        headers.insert("anthropic-beta", HeaderValue::from_static(beta));
        let scheme = private
            .extra
            .as_ref()
            .and_then(|e| e.get("anthropic_apikey_auth_scheme"))
            .and_then(Value::as_str);
        let (name, mut value) = if oauth
            || crate::accounts::dispatch::uses_bearer(
                credentials
                    .get("base_url")
                    .and_then(Value::as_str)
                    .unwrap_or(url.as_str()),
                scheme,
            ) {
            (
                "authorization",
                HeaderValue::from_str(&format!("Bearer {key}")).ok()?,
            )
        } else {
            ("x-api-key", HeaderValue::from_str(key).ok()?)
        };
        value.set_sensitive(true);
        headers.insert(name, value);
        if kind == "apikey" {
            headers.extend(crate::accounts::header_overrides::effective(credentials));
        }
        return Some(headers);
    }
    let mut bearer = HeaderValue::from_str(&format!("Bearer {key}")).ok()?;
    bearer.set_sensitive(true);
    headers.insert(AUTHORIZATION, bearer);
    if provider == Provider::OpenAI("openai") && kind == "apikey" {
        headers.extend(crate::accounts::header_overrides::effective(credentials));
    }
    Some(headers)
}

#[derive(Deserialize)]
struct Entry {
    id: Option<String>,
    slug: Option<String>,
    name: Option<String>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Listing {
    Object {
        data: Option<Vec<Entry>>,
        models: Option<Vec<Entry>>,
    },
    Array(Vec<Entry>),
}
pub(super) fn parse(body: &[u8]) -> Option<BTreeSet<String>> {
    let rows = match serde_json::from_slice(body).ok()? {
        Listing::Object { data, models } => data
            .into_iter()
            .flatten()
            .chain(models.into_iter().flatten())
            .collect(),
        Listing::Array(rows) => rows,
    };
    let ids = rows
        .into_iter()
        .filter_map(|e| {
            let raw = [e.id, e.slug, e.name]
                .into_iter()
                .flatten()
                .find(|s| !s.trim().is_empty())?;
            let id = raw
                .trim()
                .strip_prefix("models/")
                .unwrap_or(raw.trim())
                .trim();
            (!id.is_empty() && !retired(id)).then(|| id.to_owned())
        })
        .collect::<BTreeSet<_>>();
    Some(ids)
}

pub(super) struct Fetched {
    pub models: BTreeSet<String>,
    pub configured: bool,
    pub body: Vec<u8>,
}

pub(super) async fn fetch(
    store: &Store,
    provider: Provider<'_>,
    kind: &str,
    proxy_id: Option<&str>,
    private: &PrivateFields,
    direct: bool,
) -> std::result::Result<Fetched, (reqwest::StatusCode, String)> {
    use reqwest::StatusCode::{self};
    let invalid = || (StatusCode::BAD_REQUEST, provider.invalid_base().to_owned());
    let unsupported = match provider {
        Provider::Antigravity if kind != "apikey" => Some("Antigravity"),
        Provider::OpenAI(_) if !matches!(kind, "apikey" | "upstream") => Some("OpenAI"),
        _ => None,
    };
    if let Some(name) = unsupported {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Unsupported {name} account type for upstream model sync: {kind}"),
        ));
    }
    let unavailable = || {
        (
            StatusCode::BAD_GATEWAY,
            "Failed to request upstream model list".to_owned(),
        )
    };
    let url = provider
        .endpoint(&store.8.url_allowlist, &private.credentials, kind)
        .map_err(|message| (StatusCode::BAD_REQUEST, message.to_owned()))?;
    let headers = headers(provider, private, kind, &url).ok_or_else(|| {
        (
            if provider == Provider::Gemini && kind == "oauth" {
                StatusCode::BAD_GATEWAY
            } else {
                StatusCode::BAD_REQUEST
            },
            match provider {
                Provider::Anthropic if matches!(kind, "oauth" | "setup-token") => {
                    "No Anthropic access token is available"
                }
                Provider::Anthropic => "No Anthropic API key is available",
                Provider::OpenAI(_) => "No OpenAI API key is available",
                Provider::Antigravity => "No Antigravity API key is available",
                Provider::Gemini if kind == "oauth" => "Failed to get Gemini access token",
                Provider::Gemini => "No Gemini API key is available",
            }
            .into(),
        )
    })?;
    let builder = model_client(store, proxy_id, &url)
        .await
        .map_err(|bad_url| {
            if matches!(bad_url, ClientError::InvalidDestination) {
                invalid()
            } else {
                unavailable()
            }
        })?;
    let mut res = builder
        .build()
        .map_err(|_| unavailable())?
        .get(url)
        .headers(headers)
        .send()
        .await
        .map_err(|_| unavailable())?;
    let limit = model_list_limit();
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| {
        (
            StatusCode::BAD_GATEWAY,
            "Failed to read upstream model list".to_owned(),
        )
    })? {
        if chunk.len() > limit - body.len() {
            return Err((
                StatusCode::BAD_GATEWAY,
                "Upstream model list response is too large".into(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    if matches!(res.status().as_u16(), 404 | 405) && !direct {
        let ids = private
            .credentials
            .get("model_mapping")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|m| m.values())
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains('*') && !retired(s))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        if !ids.is_empty() {
            return Ok(Fetched {
                models: ids,
                configured: true,
                body: Vec::new(),
            });
        }
    }
    if !res.status().is_success() {
        return Err((
            StatusCode::BAD_GATEWAY,
            format!(
                "Upstream model list request failed with HTTP {}",
                res.status().as_u16()
            ),
        ));
    }
    let models = parse(&body).ok_or_else(|| {
        (
            StatusCode::BAD_GATEWAY,
            "Upstream model list response was not valid JSON".to_owned(),
        )
    })?;
    if models.is_empty() {
        return Err((
            StatusCode::BAD_GATEWAY,
            "Upstream returned no supported models".into(),
        ));
    }
    Ok(Fetched {
        models,
        configured: false,
        body,
    })
}

async fn refresh(
    store: &Store,
    id: &str,
    row: &ModelAccount,
    private: &mut PrivateFields,
    direct: bool,
) -> Result<()> {
    let Ok(Fetched {
        models: ids,
        configured,
        ..
    }) = fetch(
        store,
        Provider::OpenAI("openai"),
        &row.kind,
        row.proxy_id.as_deref(),
        private,
        direct,
    )
    .await
    else {
        return Ok(());
    };
    let Some(hash) = cache::config_hash(&row.platform, &row.kind, &private.credentials) else {
        return Ok(());
    };
    let now = chrono::DateTime::<chrono::Utc>::from(SystemTime::now());
    let mut snapshot = json!({"config_hash":hash,"synced_at":now,"catalog":{"models":ids}});
    if configured {
        snapshot["configured"] = true.into();
        snapshot["mapping"] = json!(ids)
    }
    let extra = private.extra.get_or_insert_with(Map::new);
    extra.insert("upstream_model_catalog".into(), snapshot);
    let sealed = crypto::seal(&store.1, id, private)?;
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=? AND envelope=? AND EXISTS (SELECT 1 FROM managed_upstream_accounts a WHERE a.id=account_id AND a.deleted_at IS NULL AND a.proxy_id IS ? AND a.platform='openai' AND a.account_type=?)")
        .bind(sealed).bind(id).bind(&row.envelope).bind(&row.proxy_id).bind(&row.kind).execute(&store.0).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatible_catalogs_use_the_openai_format_origin_and_version() {
        // No network: even with a custom Messages origin the CN account lists models
        // at its platform's OpenAI-format origin, while OpenCode has per-protocol bases.
        let policy = serde_json::from_value(json!({"enabled":false})).unwrap();
        for (platform, credentials, expected) in [
            (
                "kimi",
                json!({"api_protocol":"anthropic","account_mode":"coding","base_url":"https://messages.invalid"}),
                "https://api.kimi.com/coding/v1/models",
            ),
            (
                "zhipu",
                json!({"api_protocol":"anthropic","base_url":"https://messages.invalid"}),
                "https://open.bigmodel.cn/api/paas/v4/models",
            ),
            ("deepseek", json!({}), "https://api.deepseek.com/v1/models"),
            ("minimax", json!({}), "https://api.minimaxi.com/v1/models"),
            (
                "opencode_go",
                json!({"account_mode":"zen"}),
                "https://opencode.ai/zen/v1/models",
            ),
            (
                "opencode_go",
                json!({"base_url":"https://messages.invalid","api_base_urls":{"chat_completions":"https://models.example/v2"}}),
                "https://models.example/v2/models",
            ),
        ] {
            let provider = Provider::for_sync(platform, "apikey").unwrap();
            let url = provider
                .endpoint(&policy, credentials.as_object().unwrap(), "apikey")
                .unwrap();
            assert_eq!(url.as_str(), expected);
        }
    }
}
