use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Guide {
    enabled: bool,
    updated: Option<String>,
    bytes: usize,
}

impl Stage {
    pub(super) async fn collect_usage_guide(&mut self, pg: &mut PgConnection) -> Result<()> {
        let enabled = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.settings WHERE key='usage_guide_enabled' AND value='true')")
            .fetch_one(&mut *pg).await?;
        let row: Option<(Option<String>, String)> = sqlx::query_as(
            "SELECT CASE WHEN octet_length(value)<=$1 THEN value END, to_char(updated_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM public.settings WHERE key='usage_guide_content_md'",
        ).bind(MAX_ROW as i32).fetch_optional(pg).await?;
        let (content, updated) = match row {
            Some((value, time)) => (value.context("usage guide exceeds 1 MiB")?, Some(time)),
            None => (String::new(), None),
        };
        let guide = Guide {
            enabled,
            updated,
            bytes: content.len(),
        };
        self.write_frame("usage_guide", &serde_json::to_vec(&guide)?)?;
        if !content.is_empty() {
            self.write_frame("usage_guide_content_md", content.as_bytes())?;
        }
        Ok(())
    }

    pub(super) async fn install_usage_guide(&mut self, path: &Path) -> Result<()> {
        let guide: Guide = serde_json::from_slice(&self.read_frame("usage_guide")?)?;
        let bytes = if guide.bytes > 0 {
            Some(self.read_frame("usage_guide_content_md")?)
        } else {
            None
        };
        let body = bytes.as_deref().map(Vec::as_slice).unwrap_or_default();
        ensure!(body.len() == guide.bytes, "usage guide size mismatch");
        // A missing row uses the bundled guide. An explicit empty row renders an empty page.
        let content = guide
            .updated
            .as_ref()
            .map(|_| std::str::from_utf8(body))
            .transpose()?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let actual: (bool, Option<String>, Option<String>) = sqlx::query_as(
            "UPDATE panel_settings SET usage_guide_enabled=?1,usage_guide_content_md=?2,guide_updated_at=?3
             WHERE singleton=1 AND ((usage_guide_enabled=0 AND usage_guide_content_md IS NULL AND guide_updated_at IS NULL)
              OR (usage_guide_enabled=?1 AND usage_guide_content_md IS ?2 AND guide_updated_at IS ?3))
             RETURNING usage_guide_enabled,usage_guide_content_md,guide_updated_at",
        ).bind(guide.enabled).bind(content).bind(&guide.updated).fetch_one(&mut *tx).await.context("cannot reconcile usage guide")?;
        ensure!(
            actual.0 == guide.enabled
                && actual.1.as_deref() == content
                && actual.2 == guide.updated,
            "usage guide readback mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
