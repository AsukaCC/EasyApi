use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result};
use easyapi::Store;
use sqlx::Connection;
use std::path::Path;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn install_smtp_settings(&mut self, path: &Path, store: &Store) -> Result<()> {
        let mut values = Zeroizing::new(Vec::<String>::new());
        for name in Store::SMTP_SETTING_KEYS {
            let frame = self.read_frame(name)?;
            let value = match frame.as_slice() {
                b"\0" | b"\0\0" => "",
                bytes => std::str::from_utf8(bytes).context("invalid SMTP setting text")?,
            };
            values.push(value.to_owned());
        }
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        store
            .import_smtp_settings(
                &mut tx,
                values
                    .as_slice()
                    .try_into()
                    .context("incomplete SMTP settings frame")?,
            )
            .await?;
        let frame = self.read_frame(Store::UNSUBSCRIBE_SECRET_SETTING)?;
        let secret = match frame.as_slice() {
            b"\0" | b"\0\0" => "",
            raw => std::str::from_utf8(raw).context("invalid unsubscribe setting text")?,
        };
        store.import_unsubscribe_secret(&mut tx, secret).await?;
        let frame = self.read_frame("api_base_url")?;
        let base = match frame.as_slice() {
            b"\0" | b"\0\0" => "",
            raw => std::str::from_utf8(raw)?,
        };
        let saved:String=sqlx::query_scalar("UPDATE panel_settings SET api_base_url=?1 WHERE singleton=1 AND api_base_url IN ('',?1) RETURNING api_base_url")
            .bind(base).fetch_one(&mut *tx).await.context("candidate API base URL conflicts with source")?;
        anyhow::ensure!(saved == base, "API base URL readback mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
