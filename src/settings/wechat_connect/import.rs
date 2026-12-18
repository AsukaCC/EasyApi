use super::{Fields, NAMES, fill, get, load};
use crate::Store;
use anyhow::{Result, ensure};
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

fn effective(mut fields: Fields) -> Fields {
    let modes = ["open", "mp", "mobile"];
    let stored = get(&fields, "wechat_connect_mode").to_ascii_lowercase();
    let mode = match stored.as_str() {
        "mp" => "mp",
        "mobile" => "mobile",
        _ => "open",
    };
    let legacy_id = get(&fields, "wechat_connect_app_id").to_owned();
    let legacy_secret = Zeroizing::new(get(&fields, "wechat_connect_app_secret").to_owned());
    let explicit = modes
        .iter()
        .any(|m| !get(&fields, &format!("wechat_connect_{m}_enabled")).is_empty());
    let enabled = get(&fields, "wechat_connect_enabled") == "true";
    for m in modes {
        let flag = format!("wechat_connect_{m}_enabled");
        let active = if explicit {
            get(&fields, &flag) == "true"
        } else {
            enabled && mode == m
        };
        fields.insert(flag, active.to_string());
        fill(
            &mut fields,
            &format!("wechat_connect_{m}_app_id"),
            &legacy_id,
        );
        fill(
            &mut fields,
            &format!("wechat_connect_{m}_app_secret"),
            &legacy_secret,
        );
    }
    let active = |m: &str| get(&fields, &format!("wechat_connect_{m}_enabled")) == "true";
    let mode = if active(mode) {
        mode
    } else {
        modes.into_iter().find(|m| active(m)).unwrap_or(mode)
    };
    let scope = match (mode, get(&fields, "wechat_connect_scopes")) {
        ("mp", "snsapi_base") => "snsapi_base",
        ("mp", _) => "snsapi_userinfo",
        ("mobile", _) => "",
        _ => "snsapi_login",
    };
    fields.insert("wechat_connect_mode".into(), mode.into());
    fields.insert("wechat_connect_scopes".into(), scope.into());
    fields.insert("wechat_connect_enabled".into(), enabled.to_string());
    fill(
        &mut fields,
        "wechat_connect_frontend_redirect_url",
        "/auth/wechat/callback",
    );
    fields
}

impl Store {
    pub const WECHAT_CONNECT_KEYS: &'static [&'static str] = NAMES;

    pub async fn import_wechat_connect_settings(
        &self,
        db: &mut SqliteConnection,
        fields: std::collections::BTreeMap<String, String>,
    ) -> Result<()> {
        if fields.is_empty() {
            return Ok(());
        }
        ensure!(
            fields.keys().all(|k| NAMES.contains(&k.as_str())),
            "unrecognized WeChat setting"
        );
        let fields = effective(
            fields
                .into_iter()
                .map(|(k, v)| (k, v.trim().to_owned()))
                .collect(),
        );
        let current = load(self, db)
            .await
            .map_err(|_| anyhow::anyhow!("cannot read target WeChat configuration"))?;
        if !current.is_empty() {
            ensure!(
                effective(current) == fields,
                "target WeChat configuration conflicts with source"
            );
            return Ok(());
        }
        let plain = Zeroizing::new(serde_json::to_string(&fields)?);
        let blob = super::super::email_oauth::seal(self, super::AAD, &plain)
            .map_err(|_| anyhow::anyhow!("cannot seal WeChat configuration"))?;
        sqlx::query("INSERT INTO wechat_connect_settings(singleton,envelope) VALUES(1,?)")
            .bind(blob)
            .execute(&mut *db)
            .await?;
        let readback = load(self, db)
            .await
            .map_err(|_| anyhow::anyhow!("cannot read installed WeChat configuration"))?;
        ensure!(readback == fields, "WeChat configuration readback mismatch");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preserves_explicit_flags_and_refuses_to_replace_a_different_secret() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.sqlite")).await.unwrap();
        let mut tx = store.0.begin().await.unwrap();
        let mut raw = Fields::from([
            ("wechat_connect_enabled".into(), "true".into()),
            ("wechat_connect_mode".into(), "mp".into()),
            ("wechat_connect_app_id".into(), "synthetic-app".into()),
            (
                "wechat_connect_app_secret".into(),
                "synthetic-secret".into(),
            ),
        ]);
        let expected = effective(raw.clone());
        assert_eq!(get(&expected, "wechat_connect_mp_enabled"), "true");
        assert_eq!(get(&expected, "wechat_connect_mp_app_id"), "synthetic-app");
        raw.insert("wechat_connect_mp_enabled".into(), "false".into());
        store
            .import_wechat_connect_settings(&mut tx, raw.clone())
            .await
            .unwrap();
        store
            .import_wechat_connect_settings(&mut tx, raw.clone())
            .await
            .unwrap();
        assert!(store.wechat_payment_app(&mut tx).await.unwrap().is_none());
        let before: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM wechat_connect_settings")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        raw.insert(
            "wechat_connect_app_secret".into(),
            "different-synthetic".into(),
        );
        assert!(
            store
                .import_wechat_connect_settings(&mut tx, raw)
                .await
                .is_err()
        );
        let after: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM wechat_connect_settings")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(before, after);
    }
}
