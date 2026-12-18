use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::Store;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_captcha_settings(&mut self, pg: &mut PgConnection) -> Result<()> {
        for name in Store::CAPTCHA_PUBLIC_KEYS
            .into_iter()
            .chain(Store::CAPTCHA_PRIVATE_KEYS)
        {
            self.collect_setting(pg, name).await?;
        }
        Ok(())
    }

    pub(super) async fn collect_setting(
        &mut self,
        pg: &mut PgConnection,
        name: &str,
    ) -> Result<()> {
        let row:Option<Option<String>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(value)<=$2 THEN value END FROM public.settings WHERE key=$1")
                .bind(name).bind(MAX_ROW as i32).fetch_optional(pg).await.context("cannot read settings snapshot")?;
        let value = row
            .map(|v| v.context("setting exceeds migration bound"))
            .transpose()?
            .map(Zeroizing::new);
        let value = if name == "ops_runtime_log_config" {
            value.map(|v| Zeroizing::new(easyapi::project_legacy_logging(&v)))
        } else {
            value
        };
        // PostgreSQL text cannot contain a NUL, and spool frames must be nonempty.
        let frame: &[u8] = match value.as_ref().map(|v| v.as_str()) {
            None => b"\0",
            Some("") => b"\0\0",
            Some(value) => value.as_bytes(),
        };
        self.write_frame(name, frame)
    }

    pub(super) async fn install_captcha_settings(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let mut counts = [0i64; 2];
        for (group, names) in [
            Store::CAPTCHA_PUBLIC_KEYS.as_slice(),
            Store::CAPTCHA_PRIVATE_KEYS.as_slice(),
        ]
        .into_iter()
        .enumerate()
        {
            for name in names {
                let raw = self.read_frame(name)?;
                if raw.as_slice() == b"\0" {
                    continue;
                }
                let value = if raw.as_slice() == b"\0\0" {
                    ""
                } else {
                    std::str::from_utf8(&raw).context("invalid captcha setting text")?
                };
                store.import_captcha_setting(&mut tx, name, value).await?;
                counts[group] += 1;
            }
        }
        let (public,private):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM captcha_public_settings),(SELECT count(*) FROM captcha_private_settings)").fetch_one(&mut *tx).await?;
        ensure!(
            counts == [public, private],
            "captcha settings count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
