use super::{Error, Result, billing_probe, crypto, proxy_fallback};
use crate::{Store, proxies};
use axum::http::StatusCode;
use serde_json::Map;
use sqlx::SqliteConnection;

#[derive(Default)]
pub(super) struct Metadata {
    pub name: Option<String>,
    // An empty string is an explicit request to remove the assignment.
    pub proxy: Option<String>,
    pub probe: Option<bool>,
    pub extra: super::dto::Object,
}

#[derive(sqlx::FromRow)]
struct Target {
    id: Option<String>,
    platform: Option<String>,
    account_type: Option<String>,
    shadow: bool,
}

impl Metadata {
    pub fn requested(&self) -> bool {
        self.name.is_some()
            || self.proxy.is_some()
            || self.probe.is_some()
            || !self.extra.is_empty()
    }

    pub async fn validate(&self, db: &mut SqliteConnection, ids: &[String]) -> Result<()> {
        if self.proxy.is_none() && self.probe.is_none() {
            return Ok(());
        }
        let ids = ids
            .iter()
            .map(|id| proxies::database_uuid(id).map(|u| u.to_string()))
            .collect::<Vec<_>>();
        let rows: Vec<Target> = sqlx::query_as(
            "SELECT a.id,a.platform,a.account_type,a.parent_account_id IS NOT NULL AND a.quota_dimension='spark' AS shadow
             FROM json_each(?) j LEFT JOIN managed_upstream_accounts a ON a.id=j.value AND a.deleted_at IS NULL
             ORDER BY j.key",
        ).bind(serde_json::to_string(&ids).map_err(|_| Error::Storage)?).fetch_all(db).await?;
        if self.probe.is_some() {
            for target in &rows {
                if target.id.is_none() {
                    return Err(Error::AccountNotFound);
                }
                if target.platform.as_deref() == Some("openai") {
                    return Err(Error::Bad("Automatic billing probes are unavailable for API keys"));
                }
                if !billing_probe::eligible(
                    target.platform.as_deref().unwrap_or_default(),
                    target.account_type.as_deref().unwrap_or_default(),
                ) {
                    return Err(Error::ProxyFailure(
                        StatusCode::BAD_REQUEST,
                        "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID",
                        "account is not an API key account",
                    ));
                }
            }
        }
        if self.proxy.is_some()
            && let Some(id) = rows
                .into_iter()
                .find(|target| target.shadow)
                .and_then(|target| target.id)
        {
            return Err(Error::BulkShadowProxy(id));
        }
        Ok(())
    }

    pub async fn apply(&self, db: &mut SqliteConnection, store: &Store, id: &str) -> Result<()> {
        if let Some(name) = &self.name {
            if !super::dto::fits_name_column(name) {
                return Err(Error::Storage);
            }
            sqlx::query("UPDATE upstream_accounts SET name=? WHERE id=?")
                .bind(name)
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
        if self.proxy.is_none() && self.probe.is_none() && self.extra.is_empty() {
            return Ok(());
        }
        let (envelope, platform, kind): (Vec<u8>, String, String) = sqlx::query_as(
            "SELECT d.envelope,a.platform,a.account_type FROM managed_upstream_accounts a
                JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=?",
        )
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
        let mut fields = crypto::open(&store.1, id, &envelope)?;
        if let Some(proxy) = &self.proxy {
            let proxy = if proxy.is_empty() {
                None
            } else {
                Some(
                    proxies::database_uuid(proxy)
                        .ok_or(Error::Storage)?
                        .to_string(),
                )
            };
            sqlx::query("UPDATE upstream_accounts SET proxy_id=? WHERE id=?")
                .bind(&proxy)
                .bind(id)
                .execute(&mut *db)
                .await?;
            proxy_fallback::propagate_shadow_proxy(db, store, id, proxy.as_deref()).await?;
        }
        let extra = fields.extra.get_or_insert_with(Map::new);
        extra.extend(self.extra.clone());
        if platform == "openai" && kind == "apikey" {
            super::retired_fields::api_extra(extra);
        }
        if self.proxy.is_some() || self.probe == Some(false) {
            extra.remove("upstream_billing_probe");
        }
        if let Some(enabled) = self.probe {
            extra.insert("upstream_billing_probe_enabled".into(), enabled.into());
            if !enabled {
                extra.insert("upstream_billing_rate_sync_enabled".into(), false.into());
            }
        }
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(crypto::seal(&store.1, id, &fields)?)
            .bind(id)
            .execute(db)
            .await?;
        Ok(())
    }
}
