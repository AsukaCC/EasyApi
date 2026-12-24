use super::{Error, Result};
use crate::proxies;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
pub(super) struct Account {
    pub(super) platform: String,
    pub(super) kind: String,
    pub(super) status: String,
    pub(super) schedulable: bool,
    pub(super) cooling: bool,
    pub(super) deadline: Option<i64>,
    pub(super) proxy_id: Option<String>,
    #[sqlx(skip)]
    pub(super) proxy: Option<proxies::ForwardProxy>,
    pub(super) envelope: Vec<u8>,
}
pub(super) async fn load(
    db: &mut SqliteConnection,
    keys: &crate::auth::keys::Keys,
    id: &str,
) -> Result<Account> {
    let mut account: Account = sqlx::query_as("SELECT a.platform,a.account_type AS kind,d.status,d.schedulable,d.fingerprint_cooldown_until_us IS NOT NULL AS cooling,d.temp_unschedulable_until AS deadline,a.proxy_id,d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON a.id=d.account_id WHERE a.id=? AND a.deleted_at IS NULL")
        .bind(id).fetch_optional(&mut *db).await?.ok_or(Error::AccountNotFound)?;
    if let Some(id) = &account.proxy_id {
        account.proxy = proxies::ForwardProxy::load(db, keys, id).await.ok();
    }
    Ok(account)
}

impl Account {
    pub(super) fn proxy_identity(&self) -> Option<(&[u8], &str)> {
        self.proxy
            .as_ref()
            .map(|p| (p.tag.as_slice(), p.status.as_str()))
    }
}

pub(super) fn echoes_secret(
    credentials: &super::dto::Object,
    url: Option<&reqwest::Url>,
    proxy: Option<&proxies::ForwardProxy>,
    headers: &reqwest::header::HeaderMap,
    text: &str,
) -> bool {
    // The Messages probe adds this fixed flag itself. It is not a credential.
    let url =
        url.filter(|u| !(u.path().ends_with("/v1/messages") && u.query() == Some("beta=true")));
    let normalized = text.to_lowercase();
    let includes = |s: &str| !s.is_empty() && normalized.contains(&s.to_lowercase());
    ["api_key", "access_token", "refresh_token"]
        .iter()
        .filter_map(|key| credentials.get(*key)?.as_str())
        .map(str::trim)
        .any(includes)
        || url
            .and_then(reqwest::Url::query)
            .into_iter()
            .flat_map(|q| q.split('&'))
            .filter_map(|field| field.split_once('='))
            .any(|(_, v)| includes(v))
        || url
            .into_iter()
            .flat_map(reqwest::Url::query_pairs)
            .any(|(_, v)| includes(&v))
        || proxy.is_some_and(|p| p.echoes_secret(text))
        || headers
            .values()
            .filter(|v| v.is_sensitive())
            .filter_map(|v| v.to_str().ok())
            .any(|value| includes(value) || value.strip_prefix("Bearer ").is_some_and(includes))
}
