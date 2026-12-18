//! Project the full source records for administrative repairs alongside the login indexes.
use super::*;
use anyhow::{Context, ensure};

impl Store {
    pub async fn project_admin_email_document(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> anyhow::Result<()> {
        let doc: Value = serde_json::from_slice(raw).context("invalid email identity document")?;
        let field = |key: &str| doc[key].as_str().context("missing email identity field");
        let id = field("id")?;
        let key = field("provider_key")?;
        let subject = field("provider_subject")?;
        let tag = self.wechat_lookup_tag(b"admin/email", &[key, subject]);
        let aad = format!("email/identity/{id}");
        let blob = self
            .archive_seal(&aad, raw)
            .map_err(|_| anyhow::anyhow!("cannot seal email identity"))?;
        let saved:Vec<u8> = sqlx::query_scalar("INSERT INTO email_identity_documents(identity_id,lookup_tag,envelope)
            SELECT identity_id,?,? FROM profile_email_identities WHERE identity_id=? AND user_id=? AND provider_key=? AND subject=?
            RETURNING envelope").bind(tag).bind(blob).bind(id).bind(field("user_id")?).bind(key.trim()).bind(subject.trim()).fetch_one(db).await.context("cannot reconcile email identity")?;
        self.check_admin_projection(&aad, raw, &saved)
    }

    pub(in crate::auth) async fn project_admin_identity_channel(
        &self,
        db: &mut SqliteConnection,
        raw: &[u8],
    ) -> anyhow::Result<()> {
        let doc: Value = serde_json::from_slice(raw).context("invalid identity channel")?;
        let field = |key: &str| doc[key].as_str().context("missing identity channel field");
        let provider = field("provider_type")?;
        let key = field("provider_key")?;
        let parent = field("identity_id")?;
        let id = field("id")?;
        let tag = self.wechat_lookup_tag(
            b"admin/channel",
            &[
                provider,
                key,
                field("channel")?,
                field("channel_app_id")?,
                field("channel_subject")?,
            ],
        );
        let aad = format!("{provider}/channel/{id}");
        let blob = self
            .archive_seal(&aad, raw)
            .map_err(|_| anyhow::anyhow!("cannot seal identity channel"))?;
        let sql = if provider == "email" {
            "INSERT INTO admin_identity_channels(channel_id,lookup_tag,envelope,email_identity_id)
             SELECT ?,?,?,identity_id FROM profile_email_identities WHERE identity_id=? AND provider_key=? RETURNING envelope"
        } else {
            "INSERT INTO admin_identity_channels(channel_id,lookup_tag,envelope,connect_identity_id)
             SELECT ?,?,?,identity_id FROM profile_identity_sources WHERE identity_id=? AND provider_key=? AND provider=? RETURNING envelope"
        };
        let mut insert = sqlx::query_scalar(sql)
            .bind(id)
            .bind(tag)
            .bind(blob)
            .bind(parent)
            .bind(key.trim());
        if provider != "email" {
            insert = insert.bind(provider);
        }
        let saved: Vec<u8> = insert
            .fetch_one(db)
            .await
            .context("cannot reconcile identity channel and parent")?;
        self.check_admin_projection(&aad, raw, &saved)
    }

    fn check_admin_projection(&self, aad: &str, raw: &[u8], saved: &[u8]) -> anyhow::Result<()> {
        let opened = self
            .archive_open(aad, saved)
            .map_err(|_| anyhow::anyhow!("cannot read projected identity"))?;
        ensure!(
            opened.as_slice() == raw,
            "identity projection differs from source"
        );
        Ok(())
    }
}
