//! Bind a trusted probe observation to the same provider identity in an imported backup.
use super::{Error, Result, crypto, header_overrides, proxies};
use crate::{
    accounts::dto::{Object, Row},
    auth::keys::Keys,
};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use uuid::Uuid;

const CONFLICT: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_BILLING_PROBE_CONFLICT",
    "Billing probe account, route or account rate differs from the source snapshot",
);

#[derive(Serialize, Deserialize, PartialEq)]
struct Archived {
    identity: Vec<u8>,
    proxy: Option<Vec<u8>>,
    rate_e4: i64,
    values: Object,
}

fn identity(keys: &Keys, platform: &str, kind: &str, creds: &Object) -> Result<Vec<u8>> {
    // Normalize only the fields used by billing_probe::fetch. An unrelated model mapping
    // or an inactive header rule has no effect on the upstream serving the observation.
    let mut headers = std::collections::BTreeMap::new();
    if header_overrides::eligible(platform, kind) {
        let mut settings = Object::new();
        for name in [header_overrides::ENABLED, header_overrides::MAPPING] {
            if let Some(value) = creds.get(name) {
                settings.insert(name.into(), value.clone());
            }
        }
        header_overrides::normalize(&mut settings).map_err(|_| CONFLICT)?;
        for (name, value) in &header_overrides::effective(&settings) {
            headers.insert(name.to_string(), value.as_bytes().to_vec());
        }
    }
    let base = creds
        .get("base_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let base = if base.is_empty() && platform == "openai" {
        "https://api.openai.com"
    } else {
        base
    };
    let bytes = zeroize::Zeroizing::new(
        serde_json::to_vec(&(
            platform,
            kind,
            creds.get("api_key").and_then(|v| v.as_str()),
            base,
            headers,
        ))
        .map_err(|_| Error::Storage)?,
    );
    Ok(crypto::tag(keys, b"legacy-billing-probe-route", &bytes))
}

fn context(source: Uuid, account: &str) -> String {
    format!("legacy-billing-probe/{source}/{account}")
}

#[cfg(feature = "legacy-postgres")]
impl crate::Store {
    pub async fn archive_billing_probe(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        frame: &[u8],
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Source {
            account: String,
            platform: String,
            kind: String,
            credentials: Object,
            proxy: Option<proxies::MigrationProxy>,
            rate_multiplier: serde_json::Number,
            values: Object,
        }
        let row: Source = serde_json::from_slice(frame)
            .map_err(|_| anyhow::anyhow!("invalid billing probe source frame"))?;
        anyhow::ensure!(
            !row.values.is_empty()
                && row
                    .values
                    .keys()
                    .all(|k| super::MANAGED_FIELDS.contains(&k.as_str())),
            "unexpected billing probe fields"
        );
        let proxy = row
            .proxy
            .as_ref()
            .map(|p| -> anyhow::Result<_> {
                anyhow::ensure!(p.check().is_ok(), "invalid billing probe source proxy");
                Ok(proxies::migration_endpoint_tag(&self.1, p))
            })
            .transpose()?;
        let entry = Archived {
            identity: identity(&self.1, &row.platform, &row.kind, &row.credentials)
                .map_err(|_| anyhow::anyhow!("invalid billing probe source identity"))?,
            rate_e4: crate::groups::account_rate(&row.rate_multiplier)
                .ok_or_else(|| anyhow::anyhow!("invalid billing probe source account rate"))?,
            proxy,
            values: row.values,
        };
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&entry)?);
        let aad = context(source, &row.account);
        let cipher = crypto::seal_bytes(&self.1, &aad, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot encrypt billing probe archive"))?;
        sqlx::query("INSERT INTO legacy_account_billing_probes(account_id,envelope) VALUES(?,?)")
            .bind(&row.account)
            .bind(cipher)
            .execute(&mut *db)
            .await?;
        let saved = read(db, &self.1, source, &row.account)
            .await
            .map_err(|_| anyhow::anyhow!("cannot verify billing probe archive"))?;
        anyhow::ensure!(
            saved.as_ref() == Some(&entry),
            "billing probe archive readback mismatch"
        );
        Ok(())
    }
}

async fn read(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: &str,
) -> Result<Option<Archived>> {
    let bytes: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM legacy_account_billing_probes WHERE account_id=?")
            .bind(account)
            .fetch_optional(db)
            .await?;
    bytes
        .map(|b| crypto::open_json(keys, &context(source, account), &b))
        .transpose()
}

pub(in crate::accounts) async fn restore(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: Uuid,
    row: &mut Row,
    rate_e4: i64,
    proxy: Option<&str>,
) -> Result<()> {
    let Some(entry) = read(db, keys, source, &account.to_string()).await? else {
        return Ok(());
    };
    if entry.identity != identity(keys, &row.platform, &row.kind, &row.credentials)?
        || entry.rate_e4 != rate_e4
    {
        return Err(CONFLICT);
    }
    let tag = match proxy {
        Some(id) => Some(proxies::migration_proxy_tag(db, keys, id).await?),
        None => None,
    };
    if entry.proxy != tag {
        return Err(CONFLICT);
    }
    row.extra
        .get_or_insert_with(Object::new)
        .extend(entry.values);
    Ok(())
}
