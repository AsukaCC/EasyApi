//! Inert encrypted legacy settings retained only for import and reconciliation.
use super::Error;
use crate::Store;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const ENABLED: &str = "dingtalk_connect_enabled";
const ID: &str = "dingtalk_connect_client_id";
const SECRET: &str = "dingtalk_connect_client_secret";
const REDIRECT: &str = "dingtalk_connect_redirect_url";
const POLICY: &str = "dingtalk_connect_corp_restriction_policy";
const BYPASS: &str = "dingtalk_connect_bypass_registration";
const EMAIL: &str = "dingtalk_connect_sync_corp_email";
const NAME: &str = "dingtalk_connect_sync_display_name";
const DEPT: &str = "dingtalk_connect_sync_dept";
const KEYS: &[&str] = &[
    ENABLED,
    ID,
    SECRET,
    REDIRECT,
    POLICY,
    "dingtalk_connect_internal_corp_id",
    BYPASS,
    EMAIL,
    NAME,
    DEPT,
    "dingtalk_connect_sync_corp_email_attr_key",
    "dingtalk_connect_sync_corp_email_attr_name",
    "dingtalk_connect_sync_display_name_attr_key",
    "dingtalk_connect_sync_display_name_attr_name",
    "dingtalk_connect_sync_dept_attr_key",
    "dingtalk_connect_sync_dept_attr_name",
];

pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;

async fn stored(store: &Store, db: &mut SqliteConnection) -> Result<Patch, Error> {
    let rows: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT name,envelope FROM dingtalk_connect_settings")
            .fetch_all(db)
            .await?;
    let mut fields = Patch::new();
    for (name, envelope) in rows {
        let key = KEYS
            .iter()
            .copied()
            .find(|&k| k == name)
            .ok_or(Error::Unavailable)?;
        fields.insert(key, open(store, key, &envelope)?);
    }
    Ok(fields)
}

fn open(store: &Store, key: &str, envelope: &[u8]) -> Result<Zeroizing<String>, Error> {
    let bytes = store
        .archive_open(key, envelope)
        .map_err(|_| Error::Unavailable)?;
    Ok(Zeroizing::new(
        std::str::from_utf8(&bytes)
            .map_err(|_| Error::Unavailable)?
            .into(),
    ))
}

async fn write(
    store: &Store,
    db: &mut SqliteConnection,
    key: &str,
    value: &str,
) -> Result<(), Error> {
    let blob = store
        .archive_seal(key, value.as_bytes())
        .map_err(|_| Error::Unavailable)?;
    sqlx::query("INSERT INTO dingtalk_connect_settings(name,envelope) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET envelope=excluded.envelope")
        .bind(key).bind(blob).execute(db).await?;
    Ok(())
}

impl Store {
    #[cfg(feature = "legacy-postgres")]
    pub const DINGTALK_CONNECT_KEYS: &'static [&'static str] = KEYS;

    #[cfg(feature = "legacy-postgres")]
    pub async fn import_dingtalk_fields(
        &self,
        db: &mut SqliteConnection,
        fields: BTreeMap<String, String>,
    ) -> anyhow::Result<()> {
        use anyhow::{anyhow, ensure};
        ensure!(
            fields.keys().all(|k| KEYS.contains(&k.as_str())),
            "unexpected DingTalk setting"
        );
        let raw = stored(self, db)
            .await
            .map_err(|_| anyhow!("cannot read target DingTalk settings"))?;
        let identical = |raw: &Patch| {
            raw.len() == fields.len()
                && fields.iter().all(|(k, v)| {
                    raw.get(k.as_str())
                        .is_some_and(|stored| stored.as_str() == v)
                })
        };
        if !raw.is_empty() {
            ensure!(
                identical(&raw),
                "target DingTalk settings conflict with source"
            );
            return Ok(());
        }
        for (key, value) in &fields {
            write(self, db, key, value)
                .await
                .map_err(|_| anyhow!("cannot install DingTalk setting"))?;
        }
        ensure!(
            identical(
                &stored(self, db)
                    .await
                    .map_err(|_| anyhow!("cannot read installed DingTalk settings"))?
            ),
            "DingTalk settings readback mismatch"
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn migration_checks_raw_values_and_key_presence_before_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        let fields = BTreeMap::from([
            (ENABLED.into(), " TRUE ".to_string()),
            (SECRET.into(), "fixture".into()),
            (POLICY.into(), "".into()),
        ]);
        let mut tx = store.0.begin().await.unwrap();
        store
            .import_dingtalk_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        store
            .import_dingtalk_fields(&mut tx, fields.clone())
            .await
            .unwrap();
        let mut missing = fields.clone();
        missing.remove(POLICY);
        assert!(
            store
                .import_dingtalk_fields(&mut tx, missing)
                .await
                .is_err()
        );
        let mut conflict = fields;
        conflict.insert(SECRET.into(), "different".into());
        assert!(
            store
                .import_dingtalk_fields(&mut tx, conflict)
                .await
                .is_err()
        );
        let raw = stored(&store, &mut tx).await.ok().unwrap();
        assert_eq!(raw[SECRET].as_str(), "fixture");
        assert!(!raw.contains_key(ID));
    }
}
