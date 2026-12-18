use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, ensure};
use easyapi::Store;
use sqlx::Connection;
use std::path::Path;

#[derive(Default, serde::Serialize)]
pub(super) struct SettingRowsAudit {
    source_rows: i64,
    missing_keys: i64,
    empty_values: i64,
    verified_rows: i64,
}

impl Stage {
    pub(super) async fn install_auth_source_settings(&mut self, path: &Path) -> Result<()> {
        self.install_setting_rows(
            path,
            Store::auth_source_setting_names(),
            "auth_source_default_settings",
        )
        .await
    }

    pub(super) async fn install_registration_settings(&mut self, path: &Path) -> Result<()> {
        self.install_setting_rows(
            path,
            Store::REGISTRATION_SETTINGS.into_iter().map(String::from),
            "registration_settings",
        )
        .await
    }

    pub(super) async fn install_forwarded_ip_settings(&mut self, path: &Path) -> Result<()> {
        self.install_setting_rows(
            path,
            Store::FORWARDED_IP_SETTINGS.into_iter().map(String::from),
            "forwarded_ip_settings",
        )
        .await
    }

    pub(super) async fn install_setting_rows(
        &mut self,
        path: &Path,
        names: impl Iterator<Item = String>,
        table: &'static str,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let insert = format!("INSERT INTO {table}(name,value) VALUES(?,?)");
        let lookup = format!("SELECT value FROM {table} WHERE name=?");
        let mut audit = SettingRowsAudit::default();
        for name in names {
            let raw = self.read_setting_value(&name)?;
            let value = match raw.as_slice() {
                b"\0" => {
                    audit.missing_keys += 1;
                    continue;
                }
                b"\0\0" => {
                    audit.empty_values += 1;
                    ""
                }
                text => std::str::from_utf8(text)?,
            };
            audit.source_rows += 1;
            sqlx::query(&insert)
                .bind(&name)
                .bind(value)
                .execute(&mut *tx)
                .await?;
            let stored: String = sqlx::query_scalar(&lookup)
                .bind(&name)
                .fetch_one(&mut *tx)
                .await?;
            ensure!(stored == value, "candidate setting value mismatch");
            audit.verified_rows += 1;
        }
        let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            count == audit.source_rows,
            "candidate settings count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        self.setting_rows_audit.insert(table, audit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Seek;

    #[tokio::test]
    async fn setting_reconciliation_distinguishes_absence_and_empty_without_disclosing_values()
    -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.sqlite");
        let mut db = crate::archive::empty_copy(&path).await?;
        let source = uuid::Uuid::now_v7();
        let table = "grok_gateway_settings";
        let names = Store::GROK_GATEWAY_KEYS;
        for conflict in [true, false] {
            if conflict {
                sqlx::query("INSERT INTO grok_gateway_settings(name,value) VALUES(?,?)")
                    .bind(names[2])
                    .bind("existing")
                    .execute(&mut db)
                    .await?;
            }
            let mut stage = Stage::open(&path, source, false, crate::Mode::RehearseKeys)?;
            for (name, raw) in
                names
                    .into_iter()
                    .zip([b"synthetic-setting".as_slice(), b"\0", b"\0\0"])
            {
                stage.write_frame(name, raw)?;
            }
            stage.spool.rewind()?;
            let result = stage
                .install_setting_rows(&path, names.into_iter().map(str::to_owned), table)
                .await;
            if conflict {
                assert!(result.is_err());
                assert!(stage.setting_rows_audit.is_empty());
                let existing: Vec<String> =
                    sqlx::query_scalar("SELECT value FROM grok_gateway_settings")
                        .fetch_all(&mut db)
                        .await?;
                assert_eq!(existing, ["existing"]);
                sqlx::query("DELETE FROM grok_gateway_settings")
                    .execute(&mut db)
                    .await?;
            } else {
                result?;
                assert_eq!(
                    serde_json::to_value(&stage.setting_rows_audit)?,
                    serde_json::json!({
                        "grok_gateway_settings":{"source_rows":2,"missing_keys":1,"empty_values":1,"verified_rows":2}
                    })
                );
                let stored: Vec<(String, String)> =
                    sqlx::query_as("SELECT name,value FROM grok_gateway_settings ORDER BY name")
                        .fetch_all(&mut db)
                        .await?;
                assert_eq!(
                    stored,
                    [
                        (names[2].to_owned(), String::new()),
                        (names[0].to_owned(), "synthetic-setting".to_owned())
                    ]
                );
            }
        }
        Ok(())
    }
    #[tokio::test]
    async fn threshold_setting_migrates_original_text_and_rejects_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.sqlite");
        let mut db = crate::archive::empty_copy(&path).await?;
        let raw = r#"{ "openai": 76, "unknown": 17 }"#;
        let name = Store::ACCOUNT_SCHEDULING_THRESHOLDS;
        let mut stage = Stage::open(
            &path,
            uuid::Uuid::now_v7(),
            false,
            crate::Mode::RehearseKeys,
        )?;
        stage.write_frame(name, raw.as_bytes())?;
        stage.spool.rewind()?;
        let table = "scheduling_threshold_settings";
        stage
            .install_setting_rows(&path, std::iter::once(name.to_owned()), table)
            .await?;
        assert_eq!(stage.setting_rows_audit[table].verified_rows, 1);
        let stored: String =
            sqlx::query_scalar("SELECT value FROM scheduling_threshold_settings WHERE name=?")
                .bind(name)
                .fetch_one(&mut db)
                .await?;
        assert_eq!(stored, raw);

        sqlx::query("UPDATE scheduling_threshold_settings SET value='{}' WHERE name=?")
            .bind(name)
            .execute(&mut db)
            .await?;
        stage.spool.rewind()?;
        assert!(
            stage
                .install_setting_rows(&path, std::iter::once(name.to_owned()), table)
                .await
                .is_err()
        );
        let preserved: String =
            sqlx::query_scalar("SELECT value FROM scheduling_threshold_settings WHERE name=?")
                .bind(name)
                .fetch_one(&mut db)
                .await?;
        assert_eq!(preserved, "{}");
        Ok(())
    }

    #[tokio::test]
    async fn opencode_usage_setting_preserves_absence_empty_and_original_bytes() -> Result<()> {
        check_usage_setting_frames(Store::OPENCODE_GO_USAGE_SETTINGS).await
    }

    #[tokio::test]
    async fn ollama_usage_setting_preserves_absence_empty_and_original_bytes() -> Result<()> {
        check_usage_setting_frames(Store::OLLAMA_CLOUD_USAGE_SETTINGS).await
    }

    async fn check_usage_setting_frames(name: &'static str) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.sqlite");
        let mut db = crate::archive::empty_copy(&path).await?;
        let table = name;
        let raw = r#"{ "interval_minutes": 36, "enabled": true }"#;
        for (frame, want) in [
            (b"\0".as_slice(), None),
            (b"\0\0".as_slice(), Some("")),
            (raw.as_bytes(), Some(raw)),
        ] {
            let mut stage = Stage::open(
                &path,
                uuid::Uuid::now_v7(),
                false,
                crate::Mode::RehearseKeys,
            )?;
            stage.write_frame(name, frame)?;
            stage.spool.rewind()?;
            stage
                .install_setting_rows(&path, std::iter::once(name.to_owned()), table)
                .await?;
            assert_eq!(
                stage.setting_rows_audit[table].verified_rows,
                i64::from(want.is_some())
            );
            if want.is_some() {
                stage.spool.rewind()?;
                assert!(
                    stage
                        .install_setting_rows(&path, std::iter::once(name.to_owned()), table)
                        .await
                        .is_err()
                );
            }
            let stored: Option<String> =
                sqlx::query_scalar(&format!("SELECT value FROM {table} WHERE name=?"))
                    .bind(name)
                    .fetch_optional(&mut db)
                    .await?;
            assert_eq!(stored.as_deref(), want);
            sqlx::query(&format!("DELETE FROM {table} WHERE name=?"))
                .bind(name)
                .execute(&mut db)
                .await?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn ops_candidate_settings_reconcile_raw_text_and_rollback_on_last_conflict() -> Result<()>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("ops.sqlite");
        let mut db = crate::archive::empty_copy(&path).await?;
        let names = Store::OPS_SETTING_KEYS;
        let mut stage = Stage::open(
            &path,
            uuid::Uuid::now_v7(),
            false,
            crate::Mode::RehearseKeys,
        )?;
        let values: [&[u8]; 9] = [
            b" off ",
            br#"{ "openai_account_quota_auto_pause": { "default_threshold_5h": 0.80 } }"#,
            b"\0",
            b"\0\0",
            b"{}",
            b"true",
            b" RAW ",
            b" 120 ",
            br#"{ "persist_access_logs": true }"#,
        ];
        for (name, raw) in names.into_iter().zip(values) {
            stage.write_frame(name, raw)?;
        }
        sqlx::query("INSERT INTO ops_settings VALUES(?,?)")
            .bind(names[8])
            .bind("existing")
            .execute(&mut db)
            .await?;
        stage.spool.rewind()?;
        assert!(
            stage
                .install_setting_rows(&path, names.into_iter().map(str::to_owned), "ops_settings")
                .await
                .is_err()
        );
        let existing: Vec<String> = sqlx::query_scalar("SELECT value FROM ops_settings")
            .fetch_all(&mut db)
            .await?;
        assert_eq!(existing, ["existing"]);
        sqlx::query("DELETE FROM ops_settings")
            .execute(&mut db)
            .await?;
        stage.spool.rewind()?;
        stage
            .install_setting_rows(&path, names.into_iter().map(str::to_owned), "ops_settings")
            .await?;
        let audit = &stage.setting_rows_audit["ops_settings"];
        assert_eq!(
            (
                audit.source_rows,
                audit.verified_rows,
                audit.empty_values,
                audit.missing_keys
            ),
            (8, 8, 1, 1)
        );
        let raw: String = sqlx::query_scalar("SELECT value FROM ops_settings WHERE name=?")
            .bind(names[1])
            .fetch_one(&mut db)
            .await?;
        assert_eq!(raw.as_bytes(), values[1]);
        Ok(())
    }
}
