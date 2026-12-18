use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result};
use easyapi::Store;
use ring::aead::LessSafeKey;
use sqlx::Connection;
use std::path::Path;

// The spool is sequential and each frame authenticates its setting name.
pub(super) const ROW_SETTINGS: [(&str, &str); 2] = [
    (Store::AUDIT_RETENTION_SETTING, "audit_settings"),
    (Store::SESSION_BINDING_SETTING, "session_security_settings"),
];
pub(super) const FACTOR_SETTINGS: [&str; 2] = ["totp_enabled", "step_up_enabled"];

impl Stage {
    pub(super) async fn install_security_settings(
        &mut self,
        path: &Path,
        store: &Store,
        old: Option<&LessSafeKey>,
    ) -> Result<()> {
        let [master, moderation, prompt] = Store::SECURITY_SETTINGS;
        let master = self.read_setting_value(master)?;
        let moderation = self.read_setting_value(moderation)?;
        let prompt = self.read_setting_value(prompt)?;
        fn text(bytes: &[u8]) -> Result<Option<&str>> {
            match bytes {
                b"\0" => Ok(None),
                b"\0\0" => Ok(Some("")),
                raw => Ok(Some(
                    std::str::from_utf8(raw)
                        .ok()
                        .context("invalid security setting encoding")?,
                )),
            }
        }
        let mut db = open_copy(path).await?;
        let audit = store
            .import_security_settings(
                &mut db,
                [text(&master)?, text(&moderation)?, text(&prompt)?],
                old,
            )
            .await?;
        anyhow::ensure!(
            !audit.pre_hash_check_enabled
                || self
                    .prompt_cache_audit
                    .as_ref()
                    .is_some_and(|a| a.redis_supplied),
            "configured moderation hash lookup requires the matching Redis snapshot (EASYAPI_LEGACY_REDIS_URL_FILE)"
        );
        let [totp, step_up] = FACTOR_SETTINGS;
        let totp_frame = self.read_setting_value(totp)?;
        let step_up_frame = self.read_setting_value(step_up)?;
        let totp_source = text(&totp_frame)?;
        let step_up_source = text(&step_up_frame)?;
        let expected = (totp_source == Some("true"), step_up_source == Some("true"));
        let mut tx = db.begin().await?;
        // Only fill defaults on the unpublished candidate. Never weaken a conflicting policy.
        let saved: Option<(bool, bool)> = sqlx::query_as(
            "UPDATE panel_settings SET totp_enabled=?1,step_up_enabled=?2 WHERE singleton=1
             AND totp_enabled<=?1 AND step_up_enabled<=?2 RETURNING totp_enabled,step_up_enabled",
        )
        .bind(expected.0)
        .bind(expected.1)
        .fetch_optional(&mut *tx)
        .await?;
        anyhow::ensure!(
            saved == Some(expected),
            "candidate two-factor policy conflicts with source"
        );
        tx.commit().await?;
        let mut audit = serde_json::to_value(audit)?;
        let source_rows = [totp_source, step_up_source].into_iter().flatten().count();
        audit["two_factor_policy"] = serde_json::json!({
            "source_rows": source_rows,
            "totp_enabled": expected.0,
            "step_up_enabled": expected.1,
        });
        self.security_settings_audit = Some(audit);
        Ok(())
    }
}
