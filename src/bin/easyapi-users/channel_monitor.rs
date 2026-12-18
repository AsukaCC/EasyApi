use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::value::RawValue;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

const KEY: &str = "channel-monitor-v2-config";

#[derive(Deserialize)]
struct Snapshot<'a> {
    version: i64,
    enabled: bool,
    #[serde(borrow)]
    document: &'a RawValue,
    updated_at: String,
    updated_by: Option<String>,
}
impl Stage {
    pub(super) async fn collect_monitor_config(&mut self, pg: &mut PgConnection) -> Result<()> {
        let raw:String=sqlx::query_scalar(
            "SELECT json_build_object('version',version,'enabled',enabled,
             'updated_at',to_char(updated_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
             'updated_by',updated_by,'document',json_build_object(
               'refresh_interval_seconds',refresh_interval_seconds,'platforms',platforms,'group_ids',group_ids,
               'ignored_error_categories',ignored_error_categories,'health_thresholds',health_thresholds))::text
             FROM public.channel_monitor_v2_config WHERE id=1"
        ).fetch_one(pg).await.context("cannot read channel monitor configuration")?;
        self.write_document(KEY, Zeroizing::new(raw).as_bytes())
    }
    pub(super) async fn install_monitor_config(&mut self, path: &Path) -> Result<()> {
        let bytes = self.read_document(KEY)?;
        let cfg: Snapshot = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid source monitor configuration"))?;
        let doc = cfg.document.get();
        ensure!(
            easyapi::Store::can_read_monitor_document(doc),
            "unreadable monitor configuration"
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let result=sqlx::query("UPDATE channel_monitor_config SET version=?,source_enabled=?,document=?,updated_at=?,updated_by=?,pristine=0 WHERE singleton=1 AND pristine=1")
            .bind(cfg.version).bind(cfg.enabled).bind(doc).bind(&cfg.updated_at).bind(&cfg.updated_by)
            .execute(&mut *tx).await?;
        ensure!(
            result.rows_affected() == 1,
            "candidate already contains a monitor configuration"
        );
        let matches:bool=sqlx::query_scalar(
            "SELECT version=? AND source_enabled=? AND document=? AND updated_at=? AND updated_by IS ? AND pristine=0 FROM channel_monitor_config WHERE singleton=1"
        ).bind(cfg.version).bind(cfg.enabled).bind(doc).bind(cfg.updated_at).bind(cfg.updated_by).fetch_one(&mut *tx).await?;
        ensure!(matches, "candidate monitor configuration mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
