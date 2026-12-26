//! Inert legacy settings retained only for import and reconciliation.
use super::Error;
use crate::Store;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const ENABLED: &str = "oidc_connect_enabled";
const NAME: &str = "oidc_connect_provider_name";
const SECRET: &str = "oidc_connect_client_secret";
const SKEW: &str = "oidc_connect_clock_skew_seconds";
const PKCE: &str = "oidc_connect_use_pkce";
const VALIDATE: &str = "oidc_connect_validate_id_token";
const VERIFIED: &str = "oidc_connect_require_email_verified";
const PRIVATE: &[&str] = &[
    "oidc_connect_client_id",
    SECRET,
    "oidc_connect_issuer_url",
    "oidc_connect_discovery_url",
    "oidc_connect_authorize_url",
    "oidc_connect_token_url",
    "oidc_connect_userinfo_url",
    "oidc_connect_jwks_url",
    "oidc_connect_scopes",
    "oidc_connect_redirect_url",
    "oidc_connect_frontend_redirect_url",
    "oidc_connect_token_auth_method",
    PKCE,
    VALIDATE,
    "oidc_connect_allowed_signing_algs",
    SKEW,
    VERIFIED,
    "oidc_connect_userinfo_email_path",
    "oidc_connect_userinfo_id_path",
    "oidc_connect_userinfo_username_path",
];

pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;

async fn stored(store: &Store, db: &mut SqliteConnection) -> Result<Patch, Error> {
    let mut fields = Patch::new();
    let (enabled,name):(Option<bool>,Option<String>)=sqlx::query_as("SELECT oidc_connect_enabled,oidc_connect_provider_name FROM panel_settings WHERE singleton=1").fetch_one(&mut *db).await?;
    if let Some(v) = enabled {
        fields.insert(ENABLED, Zeroizing::new(v.to_string()));
    }
    if let Some(v) = name {
        fields.insert(NAME, Zeroizing::new(v));
    }
    let rows: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT name,envelope FROM oidc_connect_settings")
            .fetch_all(db)
            .await?;
    for (name, blob) in rows {
        let key = PRIVATE
            .iter()
            .copied()
            .find(|k| *k == name)
            .ok_or(Error::Unavailable)?;
        let plain = store
            .archive_open(key, &blob)
            .map_err(|_| Error::Unavailable)?;
        let value = std::str::from_utf8(&plain).map_err(|_| Error::Unavailable)?;
        fields.insert(key, Zeroizing::new(value.into()));
    }
    Ok(fields)
}

async fn write(
    store: &Store,
    db: &mut SqliteConnection,
    key: &str,
    value: &str,
) -> Result<(), Error> {
    match key {
        ENABLED => {
            sqlx::query("UPDATE panel_settings SET oidc_connect_enabled=? WHERE singleton=1")
                .bind(value == "true")
                .execute(db)
                .await?;
        }
        NAME => {
            sqlx::query("UPDATE panel_settings SET oidc_connect_provider_name=? WHERE singleton=1")
                .bind(value)
                .execute(db)
                .await?;
        }
        _ => {
            let envelope = store
                .archive_seal(key, value.as_bytes())
                .map_err(|_| Error::Unavailable)?;
            sqlx::query("INSERT INTO oidc_connect_settings(name,envelope) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET envelope=excluded.envelope").bind(key).bind(envelope).execute(db).await?;
        }
    }
    Ok(())
}

impl Store {
    #[cfg(feature = "legacy-postgres")]
    pub const PRIVATE_OIDC_KEYS: &'static [&'static str] = PRIVATE;

    #[cfg(feature = "legacy-postgres")]
    pub async fn import_oidc_fields(
        &self,
        db: &mut SqliteConnection,
        fields: BTreeMap<String, String>,
    ) -> anyhow::Result<()> {
        use anyhow::{anyhow, ensure};
        let mut current = stored(self, db)
            .await
            .map_err(|_| anyhow!("cannot read target OIDC settings"))?;
        current.remove(ENABLED);
        current.remove(NAME);
        ensure!(
            fields.keys().all(|key| PRIVATE.contains(&key.as_str())),
            "unexpected OIDC setting"
        );
        if !current.is_empty() {
            ensure!(
                fields.len() == current.len()
                    && fields
                        .iter()
                        .all(|(k, v)| current.get(k.as_str()).is_some_and(|got| got.as_str() == v)),
                "target OIDC configuration conflicts with source"
            );
            return Ok(());
        }
        for (key, value) in &fields {
            write(self, db, key, value)
                .await
                .map_err(|_| anyhow!("cannot install OIDC settings"))?;
        }
        let checked = stored(self, db)
            .await
            .map_err(|_| anyhow!("cannot read installed OIDC settings"))?;
        ensure!(
            fields
                .iter()
                .all(|(k, v)| checked.get(k.as_str()).is_some_and(|got| got.as_str() == v)),
            "OIDC configuration readback mismatch"
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn import_preserves_missing_flags_and_rejects_mixed_configurations() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let fields = BTreeMap::from([
            (PKCE.to_string(), "false".to_owned()),
            (SECRET.to_string(), "fixture".to_owned()),
        ]);
        let mut tx = store.0.begin().await.unwrap();
        store
            .import_oidc_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        store
            .import_oidc_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        let mut changed = fields.clone();
        changed.insert(SECRET.into(), "different".into());
        assert!(store.import_oidc_fields(&mut tx, changed).await.is_err());
        let mut extra = fields;
        extra.insert(VALIDATE.into(), "false".into());
        assert!(store.import_oidc_fields(&mut tx, extra).await.is_err());
        let raw = stored(&store, &mut tx).await.ok().unwrap();
        assert_eq!(raw.get(PKCE).unwrap().as_str(), "false");
        assert!(!raw.contains_key(VALIDATE) && !raw.contains_key(ENABLED));
        assert_eq!(raw.get(SECRET).unwrap().as_str(), "fixture");
    }
}
