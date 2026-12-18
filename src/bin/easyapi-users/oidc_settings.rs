use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

impl Stage {
    fn read_connect_fields(
        &mut self,
        keys: &[&str],
    ) -> Result<std::collections::BTreeMap<String, String>> {
        let mut fields = std::collections::BTreeMap::new();
        for &name in keys {
            let frame = self.read_frame(name)?;
            let value = match frame.as_slice() {
                b"\0" => continue,
                b"\0\0" => "",
                bytes => std::str::from_utf8(bytes).context("invalid connection setting")?,
            };
            fields.insert(name.into(), value.into());
        }
        Ok(fields)
    }

    pub(super) async fn install_private_oidc_settings(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let fields = self.read_connect_fields(easyapi::Store::PRIVATE_OIDC_KEYS)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        store.import_oidc_fields(&mut tx, fields).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }

    pub(super) async fn install_dingtalk_settings(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let fields = self.read_connect_fields(easyapi::Store::DINGTALK_CONNECT_KEYS)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        store.import_dingtalk_fields(&mut tx, fields).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }

    pub(super) async fn install_wechat_connect_settings(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let fields = self.read_connect_fields(easyapi::Store::WECHAT_CONNECT_KEYS)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        store
            .import_wechat_connect_settings(&mut tx, fields)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
    pub(super) async fn install_email_oauth_settings(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for name in easyapi::Store::EMAIL_OAUTH_KEYS {
            let frame = self.read_frame(name)?;
            let raw = match frame.as_slice() {
                b"\0" => continue,
                b"\0\0" => "",
                bytes => std::str::from_utf8(bytes).context("invalid OAuth setting text")?,
            };
            store.import_email_oauth_setting(&mut tx, name, raw).await?;
        }
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }

    pub(super) async fn collect_public_oidc(&mut self, pg: &mut PgConnection) -> Result<()> {
        let enabled: Option<bool> = sqlx::query_scalar(
            "SELECT value='true' FROM public.settings WHERE key='oidc_connect_enabled'",
        )
        .fetch_optional(&mut *pg)
        .await?;
        let name: Option<Option<String>> = sqlx::query_scalar("SELECT CASE WHEN octet_length(value)<=$1 THEN value END FROM public.settings WHERE key='oidc_connect_provider_name'")
            .bind(MAX_ROW as i32).fetch_optional(pg).await?;
        let name = name
            .map(|v| v.context("OIDC provider name exceeds migration bound"))
            .transpose()?;
        self.write_frame("public_oidc_enabled", &serde_json::to_vec(&enabled)?)?;
        // NUL cannot occur in PostgreSQL text. Keep absent distinct from a present empty value.
        self.write_frame(
            "public_oidc_name",
            match name.as_deref() {
                None => b"\0",
                Some("") => b"\0\0",
                Some(name) => name.as_bytes(),
            },
        )?;
        Ok(())
    }

    pub(super) async fn install_public_oidc(&mut self, path: &Path) -> Result<()> {
        let enabled: Option<bool> =
            serde_json::from_slice(&self.read_frame("public_oidc_enabled")?)?;
        let frame = self.read_frame("public_oidc_name")?;
        let name = match frame.as_slice() {
            b"\0" => None,
            b"\0\0" => Some(""),
            bytes => Some(std::str::from_utf8(bytes)?),
        };
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let row: (Option<bool>,Option<String>) = sqlx::query_as("UPDATE panel_settings SET oidc_connect_enabled=?1,oidc_connect_provider_name=?2
            WHERE singleton=1 AND ((oidc_connect_enabled IS NULL AND oidc_connect_provider_name IS NULL)
            OR (oidc_connect_enabled IS ?1 AND oidc_connect_provider_name IS ?2)) RETURNING oidc_connect_enabled,oidc_connect_provider_name")
            .bind(enabled).bind(name).fetch_one(&mut *tx).await.context("cannot reconcile OIDC public settings")?;
        ensure!(
            row.0 == enabled && row.1.as_deref() == name,
            "OIDC public settings readback mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
