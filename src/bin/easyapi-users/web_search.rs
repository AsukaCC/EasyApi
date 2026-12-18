//! Preserve the original proxy identity even when account JSON is imported later.
use super::{
    archive::open_copy,
    prompt_cache::Cache,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::Store;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{collections::BTreeMap, path::Path};
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_web_search(
        &mut self,
        pg: &mut PgConnection,
        cache: Option<&mut Cache>,
    ) -> Result<()> {
        let cfg:Option<Option<String>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(value)<=$2 THEN value END FROM public.settings WHERE key=$1")
            .bind(Store::WEB_SEARCH_SETTING).bind(MAX_ROW as i32).fetch_optional(&mut *pg).await?;
        let raw = cfg
            .map(|v| v.context("source web search settings exceed migration bound"))
            .transpose()?
            .map(Zeroizing::new);
        let frame: &[u8] = match raw.as_ref().map(|v| v.as_str()) {
            None => b"\0",
            Some("") => b"\0\0",
            Some(value) => value.as_bytes(),
        };
        self.write_frame(Store::WEB_SEARCH_SETTING, frame)?;
        let mut proxies = BTreeMap::new();
        for id in Store::legacy_web_search_proxies(frame)? {
            let proxy = if let Ok(uuid) = uuid::Uuid::try_parse(&id) {
                let row:Option<Option<String>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(doc)<=$2 THEN doc END FROM
                    (SELECT json_build_object('protocol',protocol,'host',host,'port',port,'username',username,'password',password)::text doc
                     FROM public.proxies WHERE id=$1::text::uuid AND deleted_at IS NULL) p")
                    .bind(uuid.to_string()).bind(MAX_ROW as i32).fetch_optional(&mut *pg).await?;
                row.map(|r| r.context("source web search proxy exceeds migration bound"))
                    .transpose()?
                    .map(|r| {
                        serde_json::from_str::<Value>(&r)
                            .ok()
                            .context("invalid source search proxy")
                    })
                    .transpose()?
            } else {
                None
            };
            proxies.insert(id, proxy);
        }
        let quota = if let Some(cache) = cache {
            let mut counters = BTreeMap::new();
            for kind in ["brave", "tavily"] {
                let key = format!("websearch:quota:{kind}");
                let (bytes, expires) = cache.relative_expiry(&key, 24).await?;
                if expires == -2 {
                    continue;
                }
                ensure!(
                    expires >= -1 && bytes.len() < 24,
                    "invalid web search counter"
                );
                let used = std::str::from_utf8(&bytes)
                    .ok()
                    .and_then(|v| v.parse::<i64>().ok())
                    .context("invalid web search quota usage")?;
                counters.insert(kind, (used, (expires >= 0).then_some(expires)));
            }
            Some(counters)
        } else {
            None
        };
        self.write_frame(
            "web-search-context",
            &Zeroizing::new(serde_json::to_vec(
                &json!({"proxies":proxies,"quota":quota}),
            )?),
        )
    }
    pub(super) async fn install_web_search(&mut self, path: &Path, store: &Store) -> Result<()> {
        let raw = self.read_frame(Store::WEB_SEARCH_SETTING)?;
        let context = self.read_frame("web-search-context")?;
        let mut db = open_copy(path).await?;
        self.web_search_audit = Some(
            store
                .install_web_search_settings(&mut db, &raw, &context)
                .await?,
        );
        Ok(())
    }
}
