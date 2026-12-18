use crate::Store;
use anyhow::{Context, Result, ensure};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

#[derive(Clone, Copy)]
pub(super) enum Provider {
    Oidc,
    Dingtalk,
}

impl Provider {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Oidc => "oidc",
            Self::Dingtalk => "dingtalk",
        }
    }
}
impl Store {
    pub(super) fn connect_identity_tag(
        &self,
        provider: Provider,
        key: &str,
        subject: &str,
    ) -> Vec<u8> {
        let secret = match provider {
            Provider::Oidc => &self.1.oidc_index,
            Provider::Dingtalk => &self.1.dingtalk_index,
        };
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("fixed size key");
        for field in [key, subject] {
            mac.update(&(field.len() as u64).to_be_bytes());
            mac.update(field.as_bytes());
        }
        mac.finalize().into_bytes().to_vec()
    }

    pub async fn project_legacy_oidc_identity(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> Result<()> {
        self.project_connect_identity(db, raw, Provider::Oidc).await
    }
    pub async fn project_legacy_dingtalk_identity(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> Result<()> {
        self.project_connect_identity(db, raw, Provider::Dingtalk)
            .await
    }

    // The candidate has already inserted the source profile and holds the write transaction.
    async fn project_connect_identity(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
        provider: Provider,
    ) -> Result<()> {
        #[derive(serde::Deserialize)]
        struct Identity {
            id: String,
            user_id: String,
            provider_type: String,
            provider_key: String,
            provider_subject: String,
        }
        let row: Identity = serde_json::from_slice(raw).context("invalid OAuth identity")?;
        ensure!(
            row.provider_type == provider.name(),
            "unexpected identity provider"
        );
        let tag = self.connect_identity_tag(provider, &row.provider_key, &row.provider_subject);
        let aad = format!("{}/identity/{}", provider.name(), row.id);
        let envelope = self
            .archive_seal(&aad, raw)
            .map_err(|_| anyhow::anyhow!("cannot seal OAuth identity"))?;
        let (insert,verify) = match provider {
            Provider::Oidc => (
                "INSERT INTO oidc_oauth_identities(identity_id,lookup_tag,envelope) VALUES(?,?,?)",
                "SELECT i.envelope FROM oidc_oauth_identities i JOIN profile_identity_sources p USING(identity_id)
                 WHERE i.lookup_tag=? AND i.identity_id=? AND p.user_id=? AND p.provider=? AND p.provider_key=?"
            ),
            Provider::Dingtalk => (
                "INSERT INTO dingtalk_oauth_identities(identity_id,lookup_tag,envelope) VALUES(?,?,?)",
                "SELECT i.envelope FROM dingtalk_oauth_identities i JOIN profile_identity_sources p USING(identity_id)
                 WHERE i.lookup_tag=? AND i.identity_id=? AND p.user_id=? AND p.provider=? AND p.provider_key=?"
            ),
        };
        sqlx::query(insert)
            .bind(&row.id)
            .bind(&tag)
            .bind(envelope)
            .execute(&mut *db)
            .await
            .context("cannot project OAuth identity")?;
        let saved: Vec<u8> = sqlx::query_scalar(verify)
            .bind(tag)
            .bind(&row.id)
            .bind(row.user_id)
            .bind(provider.name())
            .bind(row.provider_key.trim())
            .fetch_one(db)
            .await
            .context("cannot reconcile OAuth identity and owner")?;
        let opened = self
            .archive_open(&aad, &saved)
            .map_err(|_| anyhow::anyhow!("cannot read projected OAuth identity"))?;
        ensure!(
            opened.as_slice() == raw,
            "OAuth identity differs from source"
        );
        Ok(())
    }
}

use crate::auth::Error;
use serde_json::{Value, json};
#[derive(sqlx::FromRow)]
pub(in crate::auth) struct ConnectMatch {
    pub owner: String,
    pub active: bool,
    identity_id: String,
    envelope: Vec<u8>,
}

pub(super) struct IdentityClaims<'a> {
    pub provider: Provider,
    pub key: &'a str,
    pub subject: &'a str,
    pub metadata: Value,
}
impl Store {
    pub(super) async fn connect_owner(
        &self,
        db: &mut SqliteConnection,
        provider: Provider,
        key: &str,
        subject: &str,
    ) -> Result<Option<ConnectMatch>, Error> {
        let (manifest,lookup)=match provider {
            Provider::Oidc => ("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0)
                AND NOT EXISTS(SELECT 1 FROM legacy_oidc_identity_manifest JOIN legacy_usage_manifest USING(source_id,singleton))",
                "SELECT p.user_id AS owner,u.deleted_at IS NULL AND u.status='active' AS active,i.identity_id,i.envelope
                FROM oidc_oauth_identities i JOIN profile_identity_sources p USING(identity_id) JOIN users u ON u.id=p.user_id
                WHERE i.lookup_tag=? AND p.provider='oidc'"),
            Provider::Dingtalk => ("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0)
                AND NOT EXISTS(SELECT 1 FROM legacy_dingtalk_identity_manifest JOIN legacy_usage_manifest USING(source_id,singleton))",
                "SELECT p.user_id AS owner,u.deleted_at IS NULL AND u.status='active' AS active,i.identity_id,i.envelope
                FROM dingtalk_oauth_identities i JOIN profile_identity_sources p USING(identity_id) JOIN users u ON u.id=p.user_id
                WHERE i.lookup_tag=? AND p.provider='dingtalk'"),
        };
        if sqlx::query_scalar::<_, bool>(manifest)
            .fetch_one(&mut *db)
            .await?
        {
            return Err(Error::Unavailable);
        }
        Ok(sqlx::query_as(lookup)
            .bind(self.connect_identity_tag(provider, key, subject))
            .fetch_optional(db)
            .await?)
    }

    pub(super) async fn save_connect_owner(
        &self,
        db: &mut SqliteConnection,
        claims: IdentityClaims<'_>,
        existing: Option<&ConnectMatch>,
        id: &str,
        name: Option<&str>,
        avatar: Option<&str>,
    ) -> Result<(), Error> {
        let IdentityClaims {
            provider,
            key,
            subject,
            metadata,
        } = claims;
        let identity_id = existing
            .map(|v| v.identity_id.clone())
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
        let aad = format!("{}/identity/{identity_id}", provider.name());
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        let mut doc: Value = if let Some(m) = existing {
            if !m.active || m.owner != id {
                return Err(Error::IdentityOwnerConflict);
            }
            let doc: Value = serde_json::from_slice(&self.archive_open(&aad, &m.envelope)?)
                .map_err(|_| Error::Unavailable)?;
            if doc["id"] != identity_id
                || doc["user_id"] != id
                || doc["provider_type"] != provider.name()
                || doc["provider_key"] != key
                || doc["provider_subject"] != subject
            {
                return Err(Error::Unavailable);
            }
            doc
        } else {
            json!({"id":identity_id,"user_id":id,"provider_type":provider.name(),"provider_key":key,"provider_subject":subject,"created_at":now})
        };
        let mut meta = doc["metadata"].as_object().cloned().unwrap_or_default();

        meta.extend(metadata.as_object().ok_or(Error::Unavailable)?.clone());
        if let Some(n) = name {
            meta.insert("display_name".into(), n.into());
        }
        if let Some(a) = avatar {
            meta.insert("avatar_url".into(), a.into());
        }
        doc["metadata"] = Value::Object(meta);
        if doc["verified_at"].is_null() {
            doc["verified_at"] = json!(now);
        }
        doc["updated_at"] = json!(now);
        let time = chrono::DateTime::parse_from_rfc3339(
            doc["verified_at"].as_str().ok_or(Error::Unavailable)?,
        )
        .map_err(|_| Error::Unavailable)?;
        let first = |keys: &[&str]| {
            keys.iter()
                .filter_map(|k| doc["metadata"][*k].as_str())
                .map(str::trim)
                .find(|v| !v.is_empty())
        };
        let display = first(&[
            "display_name",
            "suggested_display_name",
            "username",
            "name",
            "nickname",
            "email",
        ])
        .unwrap_or(subject);
        let picture =
            first(&["avatar_url", "suggested_avatar_url", "headimgurl"]).unwrap_or_default();
        let blob = self.archive_seal(
            &aad,
            &serde_json::to_vec(&doc).map_err(|_| Error::Unavailable)?,
        )?;
        sqlx::query("INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash)
            VALUES(?,?,?,?,?,?,?) ON CONFLICT(identity_id) DO UPDATE SET sort_time_us=excluded.sort_time_us,display_name_hash=excluded.display_name_hash,avatar_url_hash=excluded.avatar_url_hash")
            .bind(&identity_id).bind(id).bind(provider.name()).bind(key).bind(time.timestamp_micros()).bind(Sha256::digest(display).to_vec()).bind(Sha256::digest(picture).to_vec()).execute(&mut *db).await?;
        let insert = match provider {
            Provider::Oidc => {
                "INSERT INTO oidc_oauth_identities(identity_id,lookup_tag,envelope) VALUES(?,?,?) ON CONFLICT(identity_id) DO UPDATE SET envelope=excluded.envelope"
            }
            Provider::Dingtalk => {
                "INSERT INTO dingtalk_oauth_identities(identity_id,lookup_tag,envelope) VALUES(?,?,?) ON CONFLICT(identity_id) DO UPDATE SET envelope=excluded.envelope"
            }
        };
        sqlx::query(insert)
            .bind(identity_id)
            .bind(self.connect_identity_tag(provider, key, subject))
            .bind(blob)
            .execute(db)
            .await?;
        Ok(())
    }
}
