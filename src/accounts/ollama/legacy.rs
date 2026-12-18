use super::*;
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

const CONFLICT: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_OLLAMA_USAGE_CONFLICT",
    "Ollama usage source, account, proxy or group state differs from the migration snapshot",
);

#[derive(Deserialize, Serialize, PartialEq)]
struct Archived {
    platform: String,
    group: String,
    proxy_tag: Option<Vec<u8>>,
    updated: DateTime<Utc>,
    values: Object,
}

fn context(source: Uuid, account: Uuid) -> String {
    format!("legacy-ollama-usage/{source}/{account}")
}

fn validate_values(keys: &Keys, values: &Object) -> Result<()> {
    if values.is_empty() || values.keys().any(|k| !MANAGED_FIELDS.contains(&k.as_str())) {
        return Err(CONFLICT);
    }
    let session = values.get(SESSION).filter(|v| !v.is_null());
    if let Some(raw) = session {
        let cipher = keys.ollama_session.as_ref().ok_or(NO_FIXED_KEY)?;
        cipher.open(raw.as_str().ok_or(CONFLICT)?)?;
    }
    if let Some(value) = values.get(AUTO).filter(|v| !v.is_null()) {
        let enabled = value.as_bool().ok_or(CONFLICT)?;
        if enabled && session.is_none() {
            return Err(CONFLICT);
        }
    }
    if let Some(raw) = values.get(SNAPSHOT).filter(|v| !v.is_null()) {
        Snapshot::read(raw).ok_or(CONFLICT)?;
    }
    Ok(())
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub async fn archive_ollama_usage(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        frame: &[u8],
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Source {
            account: Uuid,
            platform: String,
            kind: String,
            credentials: Object,
            proxy: Option<proxies::MigrationProxy>,
            updated: DateTime<Utc>,
            values: Object,
        }
        let row: Source = serde_json::from_slice(frame)
            .map_err(|_| anyhow::anyhow!("invalid source Ollama usage frame"))?;
        let group = group(&self.1, &row.platform, &row.kind, &row.credentials);
        anyhow::ensure!(
            !group.is_empty(),
            "Ollama usage source account identity is invalid"
        );
        validate_values(&self.1, &row.values).map_err(|_| anyhow::anyhow!(
            "cannot verify source Ollama usage fields or decrypt session with TOTP_ENCRYPTION_KEY"
        ))?;
        let proxy_tag = if let Some(proxy) = &row.proxy {
            anyhow::ensure!(proxy.check().is_ok(), "invalid source Ollama proxy binding");
            Some(proxies::migration_endpoint_tag(&self.1, proxy))
        } else {
            None
        };
        let entry = Archived {
            platform: row.platform,
            group,
            proxy_tag,
            updated: row.updated,
            values: row.values,
        };
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&entry)?);
        let aad = context(source, row.account);
        let sealed = crypto::seal_bytes(&self.1, &aad, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot encrypt source Ollama usage"))?;
        sqlx::query("INSERT INTO legacy_ollama_usage(account_id,envelope) VALUES(?,?)")
            .bind(row.account.to_string())
            .bind(sealed)
            .execute(&mut *db)
            .await?;
        let restored = read(db, &self.1, source, row.account)
            .await
            .map_err(|_| anyhow::anyhow!("cannot read back source Ollama usage"))?;
        anyhow::ensure!(
            restored.as_ref() == Some(&entry),
            "Ollama usage readback differs"
        );
        Ok(())
    }
}

async fn read(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: Uuid,
) -> Result<Option<Archived>> {
    let sealed: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM legacy_ollama_usage WHERE account_id=?")
            .bind(account.to_string())
            .fetch_optional(db)
            .await?;
    sealed
        .map(|bytes| crypto::open_json(keys, &context(source, account), &bytes))
        .transpose()
}

// An import can arrive after an administrator edited another member of this group.
// Check that member against its own source row before changing the shared view.
async fn check_siblings(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    tag: &str,
) -> Result<()> {
    let mut rows = sqlx::query_as::<_, (String, Vec<u8>, Option<String>, Option<Vec<u8>>)>(
        "SELECT a.id,d.envelope,b.source_account_id,u.envelope FROM upstream_account_data d
         JOIN upstream_accounts a ON a.id=d.account_id
         LEFT JOIN account_import_origins b ON b.account_id=a.id AND b.source_id=?
         LEFT JOIN legacy_ollama_usage u ON u.account_id=b.source_account_id
         WHERE d.ollama_usage_group=? AND a.deleted_at IS NULL",
    )
    .bind(source.to_string())
    .bind(tag)
    .fetch(db);
    while let Some((id, sealed, prior, original)) = rows.try_next().await? {
        let prior = prior
            .and_then(|s| Uuid::parse_str(&s).ok())
            .ok_or(CONFLICT)?;
        let expected = match original {
            Some(sealed) => {
                let entry: Archived = crypto::open_json(keys, &context(source, prior), &sealed)?;
                if entry.group != tag {
                    return Err(CONFLICT);
                }
                entry.values
            }
            None => Object::new(),
        };
        if Managed::load(&crypto::open(keys, &id, &sealed)?).values != expected {
            return Err(CONFLICT);
        }
    }
    Ok(())
}

pub(in crate::accounts) async fn restore(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: Uuid,
    row: &mut crate::accounts::dto::Row,
    proxy: Option<&str>,
) -> Result<Option<String>> {
    let Some(saved) = read(db, keys, source, account).await? else {
        return Ok(None);
    };
    let tag = group(keys, &row.platform, &row.kind, &row.credentials);
    if row.platform != saved.platform || tag != saved.group {
        return Err(CONFLICT);
    }
    let proxy_tag = match proxy {
        Some(id) => Some(proxies::migration_proxy_tag(db, keys, id).await?),
        None => None,
    };
    if proxy_tag != saved.proxy_tag {
        return Err(CONFLICT);
    }
    validate_values(keys, &saved.values)?;
    check_siblings(db, keys, source, &tag).await?;
    row.extra
        .get_or_insert_with(Object::new)
        .extend(saved.values);
    Ok(Some(
        saved
            .updated
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
    ))
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests;
