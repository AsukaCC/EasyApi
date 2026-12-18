use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

const KEYS: [&str; 15] = [
    "panel_rate_limit_settings",
    "rate_limit_429_cooldown_settings",
    "overload_cooldown_settings",
    "openai_images_oauth_unavailable_cooldown_settings",
    "beta_policy_settings",
    "stream_timeout_settings",
    "rectifier_settings",
    "openai_ttft_mode",
    "openai_fast_policy_settings",
    "openai_low_upstream_rate_priority_enabled",
    "openai_advanced_scheduler_enabled",
    "openai_advanced_scheduler_subscription_priority_enabled",
    "openai_advanced_scheduler_sticky_weighted_enabled",
    "openai_advanced_scheduler_lb_top_k",
    "openai_oauth_scheduling_rate_multiplier",
];

impl Stage {
    pub(super) async fn collect_panel_rate_limit(&mut self, pg: &mut PgConnection) -> Result<()> {
        for key in KEYS {
            let row: Option<Option<String>> = sqlx::query_scalar(
            "SELECT CASE WHEN octet_length(value)<=$2 THEN value END FROM public.settings WHERE key=$1",
        ).bind(key).bind(MAX_ROW as i32).fetch_optional(&mut *pg).await?;
            let setting = row
                .map(|v| v.context("panel rate limit setting exceeds migration bound"))
                .transpose()?;
            // PostgreSQL text cannot contain NUL; both markers are distinct from any source value.
            self.write_frame(
                key,
                match setting.as_deref() {
                    None => b"\0",
                    Some("") => b"\0\0",
                    Some(value) => value.as_bytes(),
                },
            )?;
        }
        Ok(())
    }

    pub(super) async fn install_panel_rate_limit(&mut self, path: &Path) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for key in KEYS {
            let frame = self.read_frame(key)?;
            let value = match frame.as_slice() {
                b"\0" => None,
                b"\0\0" => Some(""),
                bytes => Some(std::str::from_utf8(bytes)?),
            };
            let update = format!(
                "UPDATE panel_settings SET {key}=?1 WHERE singleton=1 AND ({key} IS NULL OR {key} IS ?1) RETURNING {key}"
            );
            let stored: Option<String> = sqlx::query_scalar(&update)
                .bind(value)
                .fetch_one(&mut *tx)
                .await
                .context("cannot reconcile rate limit setting")?;
            ensure!(
                stored.as_deref() == value,
                "panel rate limit readback mismatch"
            );
        }
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
