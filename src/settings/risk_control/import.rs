use super::{config::Config, profile::Profile, repo};
use crate::{Store, settings::security_import::credential};
use anyhow::{Context, Result, ensure};
use ring::aead::LessSafeKey;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

fn storage_config(raw: &str, old: Option<&LessSafeKey>) -> Result<Config> {
    let doc: Value = serde_json::from_str(raw)
        .ok()
        .context("invalid stored moderation JSON")?;
    ensure!(
        doc.is_object() || doc.is_null(),
        "invalid stored moderation settings"
    );
    let engine = match doc.get("engine").filter(|s| !s.is_null()) {
        None => "openai",
        Some(v) => match v.as_str() {
            Some("openai" | "") => "openai",
            Some("typesafe") => "typesafe",
            _ => anyhow::bail!("invalid stored moderation engine"),
        },
    };
    // Storage always keeps OpenAI at the top level, even when TypeSafe is selected.
    // Only copy storage fields. Request-only key deletion or replacement flags
    // must never be interpreted as migration commands.
    let mut cfg = Config::default();
    let mut patch = serde_json::to_value(&cfg.policy)?;
    for (name, value) in patch.as_object_mut().expect("policy object") {
        if let Some(saved) = doc.get(name).filter(|v| !v.is_null()) {
            *value = saved.clone();
        }
    }
    let mut profiles = json!({});
    for (name, source) in [("openai", &doc), ("typesafe", &doc["typesafe"])] {
        if source.is_null() {
            continue;
        }
        ensure!(source.is_object(), "invalid stored moderation profile");
        let mut profile = json!({});
        for key in [
            "base_url",
            "model",
            "proxy_id",
            "api_keys",
            "timeout_ms",
            "retry_count",
            "thresholds",
        ] {
            if let Some(value) = source.get(key).filter(|v| !v.is_null()) {
                profile[key] = value.clone();
            }
        }
        if name == "openai" {
            if let Some(legacy) = source.get("api_key") {
                profile["api_key"] = legacy.clone();
            }
        } else {
            // In the Go storage struct a present nested profile starts at its zero
            // value. Only an absent TypeSafe profile receives engine defaults.
            let mut stored = json!({"base_url":"","model":"","proxy_id":null,"keys":[],
                "timeout_ms":0,"retry_count":0,"thresholds":{}});
            for (key, value) in stored.as_object_mut().expect("profile object") {
                let field = if key == "keys" {
                    "api_keys"
                } else {
                    key.as_str()
                };
                if let Some(saved) = profile.get(field) {
                    *value = saved.clone();
                }
            }
            let mut imported: Profile = serde_json::from_value(stored)
                .ok()
                .context("invalid stored TypeSafe profile")?;
            for key in &mut imported.keys {
                if let Some(encoded) = key.strip_prefix("encrypted:v1:") {
                    *key = credential(old, encoded)?.to_string();
                }
            }
            cfg.profiles.insert(name.to_owned(), imported);
            continue;
        }
        profiles[name] = profile;
    }
    patch["engine_configs"] = profiles;
    cfg.apply(patch, false)
        .ok()
        .context("invalid moderation policy or profile")?;
    cfg.engine = engine.to_owned();
    Ok(cfg)
}
pub(in crate::settings) async fn import_config(
    store: &Store,
    db: &mut SqliteConnection,
    raw: &str,
    old: Option<&LessSafeKey>,
) -> Result<(usize, usize, bool)> {
    let cfg = storage_config(raw, old)?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM content_moderation_config WHERE singleton=1)",
    )
    .fetch_one(&mut *db)
    .await?;
    if !exists {
        repo::save(store, db, &cfg)
            .await
            .ok()
            .context("cannot write candidate moderation configuration")?
    }
    let saved = repo::load(store, db)
        .await
        .ok()
        .context("cannot read candidate moderation configuration")?;
    ensure!(
        serde_json::to_value(&cfg)? == serde_json::to_value(&saved)?,
        "candidate moderation configuration differs"
    );
    Ok((
        saved.profiles.len(),
        saved.profiles.values().map(|p| p.keys.len()).sum(),
        saved.policy.pre_hash_check_enabled,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_keys_and_empty_model_scope_follow_the_selected_engine() -> Result<()> {
        let doc = json!({"enabled":true,"engine":"typesafe","api_key":"synthetic-old",
            "api_keys":["synthetic-first"], "typesafe":{"api_keys":["synthetic-second"]},
            "model_filter":{"type":"include","models":[]}});
        let cfg = storage_config(&doc.to_string(), None)?;
        assert!(!cfg.in_scope(None, "any"));
        assert!(cfg.profiles["openai"].keys == ["synthetic-first", "synthetic-old"]);
        let selected = &cfg.profiles[&cfg.engine];
        assert!(selected.keys == ["synthetic-second"]);
        assert_eq!(selected.retry_count, 0);
        assert!(selected.base_url.is_empty() && selected.thresholds.is_empty());
        Ok(())
    }
}
