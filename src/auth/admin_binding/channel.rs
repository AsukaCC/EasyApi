use super::*;

impl Binding<'_> {
    pub(super) async fn write_channel(
        &self,
        db: &mut SqliteConnection,
        parent: &str,
        input: Channel,
    ) -> Result<Value> {
        let channel = input.channel.trim();
        let app = input.channel_app_id.trim();
        let subject = input.channel_subject.trim();
        if channel.len() > 20 {
            return Err(Error::IdentityChannelSave);
        }
        let wechat = self.provider == "wechat";
        let tag = if wechat {
            self.store
                .wechat_lookup_tag(b"channel", &[channel, app, subject])
        } else {
            self.store.wechat_lookup_tag(
                b"admin/channel",
                &[self.provider, self.key, channel, app, subject],
            )
        };
        let rows: Vec<Record> = if wechat {
            let [main, legacy] = self.wechat_aliases();
            sqlx::query_as("SELECT c.channel_id AS id,p.user_id AS owner,c.envelope,NULL AS stamp FROM wechat_oauth_channels c
                JOIN profile_identity_sources p USING(identity_id) WHERE c.channel_tag=? AND c.provider_key IN (?,?,?)
                ORDER BY CASE lower(c.provider_key) WHEN 'wechat-main' THEN 0 WHEN 'wechat' THEN 2 ELSE 1 END")
                .bind(&tag).bind(self.key).bind(main).bind(legacy).fetch_all(&mut *db).await?
        } else {
            sqlx::query_as("SELECT c.channel_id AS id,coalesce(e.user_id,p.user_id) AS owner,c.envelope,NULL AS stamp FROM admin_identity_channels c
                LEFT JOIN profile_email_identities e ON e.identity_id=c.email_identity_id LEFT JOIN profile_identity_sources p ON p.identity_id=c.connect_identity_id
                WHERE c.lookup_tag=?").bind(&tag).fetch_all(&mut *db).await?
        };
        if rows.iter().any(|r| r.owner != self.user) {
            return Err(crate::auth::Error::WechatChannelConflict.into());
        }
        let mut doc = self.document(
            "channel",
            rows.first(),
            json!({"identity_id":parent,"channel":channel,
            "channel_app_id":app,"channel_subject":subject}),
            input.metadata.as_ref(),
        )?;
        let blob = self.seal("channel", &doc)?;
        let id = doc["id"].as_str().ok_or(Error::Data)?;
        if wechat {
            sqlx::query("INSERT INTO wechat_oauth_channels(channel_id,identity_id,provider_key,channel_tag,envelope) VALUES(?,?,?,?,?)
                ON CONFLICT(channel_id) DO UPDATE SET identity_id=excluded.identity_id,provider_key=excluded.provider_key,envelope=excluded.envelope")
                .bind(id).bind(parent).bind(self.canonical_key()).bind(tag).bind(blob).execute(db).await?;
        } else {
            sqlx::query("INSERT INTO admin_identity_channels(channel_id,email_identity_id,connect_identity_id,lookup_tag,envelope) VALUES(?,?,?,?,?)
                ON CONFLICT(channel_id) DO UPDATE SET email_identity_id=excluded.email_identity_id,connect_identity_id=excluded.connect_identity_id,envelope=excluded.envelope")
                .bind(id).bind((self.provider=="email").then_some(parent)).bind((self.provider!="email").then_some(parent))
                .bind(tag).bind(blob).execute(db).await?;
        }
        doc.as_object_mut().ok_or(Error::Data)?.retain(|key, _| {
            matches!(
                key.as_str(),
                "channel"
                    | "channel_app_id"
                    | "channel_subject"
                    | "metadata"
                    | "created_at"
                    | "updated_at"
            )
        });
        Ok(doc)
    }
}
