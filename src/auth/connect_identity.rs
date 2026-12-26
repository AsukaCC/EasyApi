use crate::Store;
use anyhow::{Context, Result, ensure};
use hmac::{Hmac, Mac};
use sha2::Sha256;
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
