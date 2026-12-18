//! Read release metadata for the binary built from this repository.
use crate::{Store, model_channels::PricingConfig};
use reqwest::{Client, Url, header};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;

pub(super) const REPOSITORY: &str = "AsukaCC/EasyApi";

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Release {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    #[serde(flatten)]
    pub info: ReleaseInfo,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct ReleaseInfo {
    #[serde(deserialize_with = "crate::proxies::null_default")]
    pub name: String,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    pub body: String,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    pub published_at: String,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    pub html_url: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    pub(super) assets: Vec<Asset>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Asset {
    pub(super) name: String,
    #[serde(alias = "browser_download_url")]
    pub(super) download_url: String,
    pub(super) size: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) id: Option<u64>,
}

pub(super) fn public_info<S: serde::Serializer>(
    info: &Option<ReleaseInfo>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut data = serde_json::to_value(info).map_err(serde::ser::Error::custom)?;
    if let Some(assets) = data
        .get_mut("assets")
        .and_then(serde_json::Value::as_array_mut)
    {
        for asset in assets
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
        {
            asset.remove("digest");
            asset.remove("id");
        }
    }
    data.serialize(serializer)
}

fn client(config: &PricingConfig) -> Result<Client, String> {
    let builder = Client::builder()
        .timeout(Duration::from_secs(30))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() < 10
                && url.scheme() == "https"
                && url.host_str() == Some("api.github.com")
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }));
    config
        .update_proxy(builder)?
        .build()
        .map_err(|_| "Failed to initialize release client".into())
}

pub(in crate::settings) async fn fetch<T: DeserializeOwned>(
    store: &Store,
    repo: &'static str,
    suffix: &str,
) -> Result<T, String> {
    fetch_with_limit(store, repo, suffix, 1024 * 1024).await
}

pub(in crate::settings) async fn fetch_with_limit<T: DeserializeOwned>(
    store: &Store,
    repo: &'static str,
    suffix: &str,
    limit: usize,
) -> Result<T, String> {
    let url = Url::parse(&format!(
        "https://api.github.com/repos/{repo}/releases{suffix}"
    ))
    .expect("fixed GitHub releases endpoint");
    let mut request = client(&store.8.pricing)?
        .get(url)
        .header(header::ACCEPT, "application/vnd.github.v3+json")
        .header(
            header::USER_AGENT,
            concat!("EasyApi-Updater/", env!("CARGO_PKG_VERSION")),
        );
    if let Ok(token) = std::env::var("UPDATE_GITHUB_TOKEN")
        && !token.is_empty()
    {
        request = request.bearer_auth(token);
    }
    let response = request
        .send()
        .await
        .map_err(|_| "Failed to request GitHub releases")?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "GitHub API returned {}",
            response.status().as_u16()
        ));
    }
    crate::accounts::bounded_json_with_limit(response, limit)
        .await
        .map_err(|_| "Failed to read GitHub release metadata".into())
}

pub(super) async fn latest(store: &Store) -> Result<Release, String> {
    fetch(store, REPOSITORY, "/latest").await
}

pub(super) async fn recent(store: &Store) -> Result<Vec<Option<Release>>, String> {
    fetch(store, REPOSITORY, "?per_page=15").await
}
