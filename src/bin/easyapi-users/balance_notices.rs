use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

const ENABLED: &str = "balance_low_notify_enabled";
const THRESHOLD: &str = "balance_low_notify_threshold";
const RECHARGE: &str = "balance_low_notify_recharge_url";

impl Stage {
    pub(super) async fn collect_balance_notices(&mut self, pg: &mut PgConnection) -> Result<()> {
        for (key, default) in [
            (ENABLED, "false"),
            (THRESHOLD, "0.00000000"),
            (RECHARGE, ""),
        ] {
            let row: Option<Option<String>> = sqlx::query_scalar(
                "SELECT CASE WHEN octet_length(value) <= $2 THEN value END FROM public.settings WHERE key=$1",
            ).bind(key).bind(MAX_ROW as i32).fetch_optional(&mut *pg).await?;
            let value = match row {
                None => default.to_owned(),
                Some(value) => value.context("balance notice setting exceeds migration bound")?,
            };
            // PostgreSQL text excludes NUL. An empty value still needs a nonempty spool frame.
            self.write_frame(
                key,
                if value.is_empty() {
                    b"\0"
                } else {
                    value.as_bytes()
                },
            )?;
        }
        Ok(())
    }

    pub(super) async fn install_balance_notices(&mut self, path: &Path) -> Result<()> {
        let enabled = self.read_frame(ENABLED)?.as_slice() == b"true";
        let threshold = self.read_frame(THRESHOLD)?;
        let threshold = decode_text(&threshold)?;
        let recharge = self.read_frame(RECHARGE)?;
        let recharge = decode_text(&recharge)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let actual: (bool,String,String) = sqlx::query_as(
            "UPDATE panel_settings SET balance_low_notify_enabled=?1,balance_low_notify_threshold=?2,balance_low_notify_recharge_url=?3
             WHERE singleton=1 AND ((balance_low_notify_enabled=0 AND balance_low_notify_threshold='0.00000000' AND balance_low_notify_recharge_url='')
             OR (balance_low_notify_enabled=?1 AND balance_low_notify_threshold=?2 AND balance_low_notify_recharge_url=?3))
             RETURNING balance_low_notify_enabled,balance_low_notify_threshold,balance_low_notify_recharge_url",
        ).bind(enabled).bind(threshold).bind(recharge).fetch_one(&mut *tx).await.context("cannot reconcile balance notice settings")?;
        ensure!(
            actual.0 == enabled && actual.1 == threshold && actual.2 == recharge,
            "balance notice settings readback mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}

fn decode_text(bytes: &[u8]) -> Result<&str> {
    Ok(if bytes == b"\0" {
        ""
    } else {
        std::str::from_utf8(bytes)?
    })
}
