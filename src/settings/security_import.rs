//! Legacy security settings are installed only in the private migration candidate.
use super::{prompt_audit, risk_control};
use crate::Store;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::aead::{Aad, LessSafeKey, Nonce};
use serde::Serialize;
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

pub(super) fn credential(old: Option<&LessSafeKey>, blob: &str) -> Result<Zeroizing<String>> {
    let key = old.context("legacy encryption key required for audit credentials")?;
    let mut bytes = Zeroizing::new(
        STANDARD
            .decode(blob)
            .ok()
            .context("invalid audit credential envelope")?,
    );
    let (nonce, data) = bytes
        .split_at_mut_checked(12)
        .context("invalid audit credential envelope")?;
    let nonce = Nonce::try_assume_unique_for_key(nonce)
        .ok()
        .context("invalid audit credential nonce")?;
    let plain = key
        .open_in_place(nonce, Aad::empty(), data)
        .ok()
        .context("cannot authenticate audit credential")?;
    Ok(Zeroizing::new(
        std::str::from_utf8(plain)
            .ok()
            .context("invalid audit credential text")?
            .to_owned(),
    ))
}

#[derive(Default, Serialize)]
pub struct SecuritySettingsAudit {
    source_settings: usize,
    master_enabled: bool,
    pub pre_hash_check_enabled: bool,
    moderation_profiles: usize,
    moderation_keys: usize,
    prompt_nodes: usize,
    prompt_tokens: usize,
    prompt_config_version: Option<i64>,
}

impl Store {
    pub const SECURITY_SETTINGS: [&'static str; 3] = [
        "risk_control_enabled",
        "content_moderation_config",
        "prompt_audit_config",
    ];

    pub async fn import_security_settings(
        &self,
        db: &mut SqliteConnection,
        values: [Option<&str>; 3],
        old: Option<&LessSafeKey>,
    ) -> Result<SecuritySettingsAudit> {
        use sqlx::Connection;
        // Fixed upstream reads the master switch as an exact string comparison.
        let [flag, moderation, prompt] = values;
        let enabled = flag == Some("true");
        let mut tx = db.begin().await?;
        let before = risk_control::enabled(&mut tx).await?;
        let mut audit = SecuritySettingsAudit {
            source_settings: values.iter().flatten().count(),
            master_enabled: enabled,
            ..Default::default()
        };
        ensure!(
            !before || enabled,
            "candidate risk control switch conflicts with source"
        );
        if let Some(raw) = moderation.filter(|s| !s.trim().is_empty()) {
            let (profiles, keys, check_hashes) =
                risk_control::import_config(self, &mut tx, raw, old).await?;
            audit.moderation_profiles = profiles;
            audit.moderation_keys = keys;
            audit.pre_hash_check_enabled = check_hashes;
        } else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM content_moderation_config)")
                    .fetch_one(&mut *tx)
                    .await?;
            ensure!(!exists, "candidate moderation setting absent in source");
        }
        if let Some(raw) = prompt.filter(|s| !s.trim().is_empty()) {
            let (nodes, tokens, version) =
                prompt_audit::import_config(self, &mut tx, raw, old).await?;
            audit.prompt_nodes = nodes;
            audit.prompt_tokens = tokens;
            audit.prompt_config_version = Some(version);
        } else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM prompt_audit_config)")
                    .fetch_one(&mut *tx)
                    .await?;
            ensure!(!exists, "candidate prompt audit setting absent in source");
        }
        if enabled != before {
            sqlx::query("UPDATE panel_settings SET risk_control_enabled=? WHERE singleton=1")
                .bind(enabled)
                .execute(&mut *tx)
                .await?;
        }
        ensure!(
            risk_control::enabled(&mut tx).await? == enabled,
            "risk control switch readback mismatch"
        );
        tx.commit().await?;
        Ok(audit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::aead::{AES_256_GCM, UnboundKey};
    use serde_json::json;

    #[tokio::test]
    async fn encrypted_profiles_and_prompt_nodes_migrate_atomically() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("migration.sqlite")).await?;
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &[3; 32]).unwrap());
        let seal = |nonce: u8, value: &str| {
            let mut bytes = value.as_bytes().to_vec();
            key.seal_in_place_append_tag(
                Nonce::assume_unique_for_key([nonce; 12]),
                Aad::empty(),
                &mut bytes,
            )
            .unwrap();
            STANDARD.encode([[nonce; 12].as_slice(), &bytes].concat())
        };
        let risk=json!({"enabled":true,"engine":"typesafe","api_keys":["synthetic-openai"],"api_key":"synthetic-legacy",
            "group_ids":["group-fixture"],"all_groups":false,
            "typesafe":{"model":"alternate","api_keys":[format!("encrypted:v1:{}",seal(1,"synthetic-typesafe"))]}}).to_string();
        let prompt=json!({"enabled":true,"blocking_enabled":true,"config_version":42,"updated_by":"fixture",
            "endpoints":[{"enabled":true,"name":"worker","id":"node","base_url":"http://localhost:9000","token_ciphertext":seal(2,"synthetic-node")}]}).to_string();
        let mut db = store.0.acquire().await?;
        let values = [Some("true"), Some(risk.as_str()), Some(prompt.as_str())];
        let broken = prompt.replace("token_ciphertext\":\"", "token_ciphertext\":\"!");
        assert!(
            store
                .import_security_settings(
                    &mut db,
                    [values[0], values[1], Some(&broken)],
                    Some(&key)
                )
                .await
                .is_err()
        );
        assert!(!risk_control::enabled(&mut db).await?);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM content_moderation_config")
                .fetch_one(&mut *db)
                .await?,
            0
        );
        let result = store
            .import_security_settings(&mut db, values, Some(&key))
            .await?;
        assert_eq!(
            (
                result.moderation_keys,
                result.prompt_nodes,
                result.prompt_tokens
            ),
            (3, 1, 1)
        );
        assert_eq!(result.prompt_config_version, Some(42));
        store
            .import_security_settings(&mut db, values, Some(&key))
            .await?;
        for absent in [[values[0], None, values[2]], [values[0], values[1], None]] {
            assert!(
                store
                    .import_security_settings(&mut db, absent, Some(&key))
                    .await
                    .is_err()
            );
        }
        let changed = risk.replace("synthetic-openai", "synthetic-other");
        assert!(
            store
                .import_security_settings(
                    &mut db,
                    [values[0], Some(&changed), values[2]],
                    Some(&key)
                )
                .await
                .is_err()
        );
        let stored: String = sqlx::query_scalar("SELECT config FROM prompt_audit_config")
            .fetch_one(&mut *db)
            .await?;
        assert!(!stored.contains("synthetic-node"));
        Ok(())
    }
}
