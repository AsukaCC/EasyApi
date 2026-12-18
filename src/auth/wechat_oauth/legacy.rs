use crate::Store;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sqlx::SqliteConnection;

#[derive(Deserialize)]
struct Identity {
    id: String,
    user_id: String,
    provider_key: String,
    provider_subject: String,
}

#[derive(Deserialize)]
struct Channel {
    id: String,
    identity_id: String,
    provider_type: String,
    provider_key: String,
    channel: String,
    channel_app_id: String,
    channel_subject: String,
}

impl Store {
    pub async fn project_legacy_wechat_identity(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> Result<()> {
        let row: Identity = serde_json::from_slice(raw).context("invalid WeChat identity")?;
        let aad = format!("wechat/identity/{}", row.id);
        let tag = self.wechat_lookup_tag(b"subject", &[&row.provider_subject]);
        let envelope = self
            .archive_seal(&aad, raw)
            .map_err(|_| anyhow::anyhow!("cannot seal WeChat identity"))?;
        sqlx::query(
            "INSERT INTO wechat_oauth_identities(identity_id,provider_key,subject_tag,envelope)
             VALUES(?,?,?,?)",
        )
        .bind(&row.id)
        .bind(&row.provider_key)
        .bind(&tag)
        .bind(envelope)
        .execute(&mut *db)
        .await
        .context("cannot project WeChat identity")?;
        let saved: Vec<u8> = sqlx::query_scalar(
            "SELECT i.envelope FROM wechat_oauth_identities i
             JOIN profile_identity_sources p USING(identity_id)
             WHERE i.provider_key=? AND i.subject_tag=? AND p.identity_id=?
               AND p.user_id=? AND p.provider='wechat' AND p.provider_key=?",
        )
        .bind(&row.provider_key)
        .bind(tag)
        .bind(&row.id)
        .bind(&row.user_id)
        .bind(row.provider_key.trim())
        .fetch_one(db)
        .await
        .context("cannot reconcile WeChat identity and owner")?;
        self.verify_wechat_projection(&aad, raw, &saved)
    }

    pub async fn project_legacy_identity_channel(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> Result<()> {
        let row: Channel = serde_json::from_slice(raw).context("invalid identity channel")?;
        if matches!(row.provider_type.as_str(), "email" | "oidc" | "dingtalk") {
            return self.project_admin_identity_channel(db, raw).await;
        }
        if row.provider_type != "wechat" {
            return Ok(());
        }
        let aad = format!("wechat/channel/{}", row.id);
        let tag = self.wechat_lookup_tag(
            b"channel",
            &[&row.channel, &row.channel_app_id, &row.channel_subject],
        );
        let envelope = self
            .archive_seal(&aad, raw)
            .map_err(|_| anyhow::anyhow!("cannot seal WeChat channel"))?;
        sqlx::query(
            "INSERT INTO wechat_oauth_channels(channel_id,identity_id,provider_key,channel_tag,envelope)
             VALUES(?,?,?,?,?)")
            .bind(&row.id).bind(&row.identity_id).bind(&row.provider_key).bind(&tag).bind(envelope)
            .execute(&mut *db).await.context("cannot project WeChat channel")?;
        let saved: Vec<u8> = sqlx::query_scalar(
            "SELECT c.envelope FROM wechat_oauth_channels c JOIN wechat_oauth_identities i USING(identity_id)
             WHERE c.provider_key=? AND c.channel_tag=? AND c.channel_id=? AND c.identity_id=?",
        )
        .bind(&row.provider_key)
        .bind(tag)
        .bind(&row.id)
        .bind(&row.identity_id)
        .fetch_one(db)
        .await
        .context("cannot reconcile WeChat channel and parent identity")?;
        self.verify_wechat_projection(&aad, raw, &saved)
    }

    fn verify_wechat_projection(&self, aad: &str, raw: &[u8], saved: &[u8]) -> Result<()> {
        let opened = self
            .archive_open(aad, saved)
            .map_err(|_| anyhow::anyhow!("cannot read projected WeChat record"))?;
        ensure!(
            opened.as_slice() == raw,
            "WeChat identity projection differs from source"
        );
        Ok(())
    }
}
