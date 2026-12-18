//! Install the source configuration and its Redis counters in the private candidate.
use super::{Config, repo};
use crate::{
    Store,
    proxies::{MigrationProxy, migration_endpoint_tag, migration_proxy_identity},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection};
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct ContextData {
    proxies: BTreeMap<String, Option<MigrationProxy>>,
    quota: Option<BTreeMap<String, (i64, Option<i64>)>>,
}

fn decode(raw: &[u8]) -> Result<Option<Config>> {
    if raw == b"\0" {
        return Ok(None);
    }
    if matches!(raw, b"\0\0" | b"") {
        return Ok(Some(Config::default()));
    }
    let cfg: Config = serde_json::from_slice::<Option<Config>>(raw)
        .ok()
        .context("invalid source web search settings")?
        .unwrap_or_default();
    cfg.validate()
        .map_err(|_| anyhow::anyhow!("invalid source web search providers"))?;
    Ok(Some(cfg))
}
impl Store {
    pub fn legacy_web_search_proxies(raw: &[u8]) -> Result<Vec<String>> {
        let mut ids = decode(raw)?
            .unwrap_or_default()
            .providers
            .into_iter()
            .filter_map(|p| p.proxy_id)
            .collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    pub async fn install_web_search_settings(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
        state: &[u8],
    ) -> Result<Value> {
        let cfg = decode(raw)?;
        let state: ContextData = serde_json::from_slice(state)
            .ok()
            .context("invalid web search migration context")?;
        let mut tx = db.begin().await?;
        let saved =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM web_search_settings)")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            !saved || cfg.is_some(),
            "candidate web search setting absent in source"
        );
        if !saved {
            let orphan: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM web_search_providers)")
                    .fetch_one(&mut *tx)
                    .await?;
            ensure!(!orphan, "candidate search providers lack configuration");
        }
        if let Some(cfg) = &cfg {
            if !saved {
                // An old enabled configuration can contain a provider without a usable key.
                // Import it verbatim; its search attempts will skip that provider.
                repo::replace(self, &mut tx, cfg, false)
                    .await
                    .map_err(|_| anyhow::anyhow!("cannot seal source web search settings"))?;
            }
            for p in &cfg.providers {
                let Some(id) = &p.proxy_id else { continue };
                let proxy = state
                    .proxies
                    .get(id)
                    .context("source web search proxy snapshot missing")?;
                let tag = proxy
                    .as_ref()
                    .map(|row| migration_proxy_identity(&self.1, row).0);
                let endpoint = proxy
                    .as_ref()
                    .map(|row| migration_endpoint_tag(&self.1, row));
                if !saved {
                    sqlx::query("UPDATE web_search_providers SET imported_proxy=1,proxy_identity=?,proxy_endpoint=? WHERE kind=?")
                        .bind(&tag).bind(&endpoint).bind(&p.kind).execute(&mut *tx).await?;
                }
                let actual: Option<(bool, Option<Vec<u8>>, Option<Vec<u8>>)> = sqlx::query_as(
                    "SELECT imported_proxy,proxy_identity,proxy_endpoint FROM web_search_providers WHERE kind=?",
                )
                .bind(&p.kind)
                .fetch_optional(&mut *tx)
                .await?;
                ensure!(
                    actual == Some((true, tag, endpoint)),
                    "candidate web search proxy binding conflict"
                );
            }
            let actual = repo::stored_config(self, &mut tx, false)
                .await
                .map_err(|_| anyhow::anyhow!("cannot read candidate web search settings"))?;
            ensure!(
                actual.enabled == cfg.enabled
                    && actual.providers.len() == cfg.providers.len()
                    && actual
                        .providers
                        .iter()
                        .zip(&cfg.providers)
                        .all(|(a, b)| a.kind == b.kind
                            && a.api_key == b.api_key
                            && a.proxy_id == b.proxy_id
                            && a.quota_limit == b.quota_limit
                            && a.subscribed_at == b.subscribed_at
                            && a.expires_at == b.expires_at),
                "candidate web search configuration conflict"
            );
        }
        let mut quota_rows = 0;
        if let Some(expected) = &state.quota {
            let has_counters: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM web_search_quota)")
                    .fetch_one(&mut *tx)
                    .await?;
            // A repeated import must compare even a missing row: an operator may have reset it.
            let install_counters = !saved && !has_counters;
            for (kind, (used, expires)) in expected {
                ensure!(
                    matches!(kind.as_str(), "brave" | "tavily"),
                    "invalid source search quota"
                );
                if install_counters {
                    sqlx::query("INSERT INTO web_search_quota VALUES(?,?,?)")
                        .bind(kind)
                        .bind(used)
                        .bind(expires)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            let actual: Vec<(String, i64, Option<i64>)> =
                sqlx::query_as("SELECT kind,used,expires_ms FROM web_search_quota")
                    .fetch_all(&mut *tx)
                    .await?;
            ensure!(
                actual.len() == expected.len()
                    && actual
                        .iter()
                        .all(|(k, u, e)| expected.get(k) == Some(&(*u, *e))),
                "candidate web search quota conflict"
            );
            quota_rows = actual.len();
        }
        tx.commit().await?;
        Ok(
            json!({"source_setting":cfg.is_some(),"providers":cfg.map_or(0,|c|c.providers.len()),"source_proxies":state.proxies.len(),"redis_supplied":state.quota.is_some(),"quota_rows":quota_rows}),
        )
    }
}
