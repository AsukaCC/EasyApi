use super::callback::Profile;
use crate::{Store, auth::Error};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
impl Store {
    pub(in crate::auth) fn wechat_lookup_tag(&self, kind: &[u8], parts: &[&str]) -> Vec<u8> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.1.wechat_index).expect("fixed size key");
        mac.update(kind);
        for part in parts {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        mac.finalize().into_bytes().to_vec()
    }
}

#[derive(sqlx::FromRow)]
struct Record {
    id: String,
    owner: String,
    deleted: bool,
    status: String,
    envelope: Vec<u8>,
}

pub(super) struct Matches {
    subjects: Vec<Record>,
    channels: Vec<Record>,
    legacy: Vec<Record>,
}

impl Matches {
    pub(super) fn check_target(&self, id: &str) -> Result<(), Error> {
        // Changing the owner of a soft-deleted identity would also move its other channels.
        for row in self.subjects.iter().chain(&self.legacy) {
            if row.owner != id {
                return Err(Error::IdentityOwnerConflict);
            }
        }
        if self.channels.iter().any(|r| r.owner != id) {
            return Err(Error::WechatChannelConflict);
        }
        Ok(())
    }

    pub(super) fn owner(&self) -> Result<Option<&str>, Error> {
        let mut owner = None;
        for (rows, channel) in [
            (&self.subjects, false),
            (&self.channels, true),
            (&self.legacy, false),
        ] {
            for row in rows.iter().filter(|r| !r.deleted) {
                if row.status != "active" {
                    return Err(Error::Inactive);
                }
                if owner.is_some_and(|id| id != row.owner) {
                    return Err(if channel {
                        Error::WechatChannelConflict
                    } else {
                        Error::IdentityOwnerConflict
                    });
                }
                owner = Some(row.owner.as_str());
            }
        }
        Ok(owner)
    }
}

impl Store {
    async fn wechat_subjects(
        &self,
        db: &mut SqliteConnection,
        subject: &str,
    ) -> Result<Vec<Record>, Error> {
        Ok(sqlx::query_as("SELECT i.identity_id AS id,p.user_id AS owner,u.deleted_at IS NOT NULL AS deleted,u.status,i.envelope
            FROM wechat_oauth_identities i JOIN profile_identity_sources p USING(identity_id) JOIN users u ON u.id=p.user_id
            WHERE i.subject_tag=? AND i.provider_key IN ('wechat-main','wechat') ORDER BY i.provider_key='wechat-main' DESC")
            .bind(self.wechat_lookup_tag(b"subject", &[subject])).fetch_all(db).await?)
    }

    pub(super) async fn wechat_matches(
        &self,
        db: &mut SqliteConnection,
        p: &Profile,
    ) -> Result<Matches, Error> {
        let incomplete: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0)
            AND NOT EXISTS(SELECT 1 FROM legacy_wechat_identity_manifest w JOIN legacy_usage_manifest h USING(source_id,singleton))")
            .fetch_one(&mut *db).await?;
        if incomplete {
            return Err(Error::Unavailable);
        }
        let subjects = self.wechat_subjects(db, &p.subject).await?;
        let channels = if p.openid.is_empty() {
            Vec::new()
        } else {
            sqlx::query_as("SELECT c.channel_id AS id,p.user_id AS owner,u.deleted_at IS NOT NULL AS deleted,u.status,c.envelope
                FROM wechat_oauth_channels c JOIN profile_identity_sources p USING(identity_id) JOIN users u ON u.id=p.user_id
                WHERE c.channel_tag=? AND c.provider_key IN ('wechat-main','wechat') ORDER BY c.provider_key='wechat-main' DESC")
                .bind(self.wechat_lookup_tag(b"channel", &[&p.channel,&p.channel_app_id,&p.openid])).fetch_all(&mut *db).await?
        };
        let legacy = if p.openid.is_empty() || p.openid == p.subject {
            Vec::new()
        } else {
            self.wechat_subjects(db, &p.openid).await?
        };
        Ok(Matches {
            subjects,
            channels,
            legacy,
        })
    }

    fn wechat_document(
        &self,
        kind: &str,
        record: Option<&Record>,
        fields: Value,
        metadata: &Value,
    ) -> Result<(String, Vec<u8>, Value), Error> {
        let id = record
            .map(|r| r.id.clone())
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
        let aad = format!("wechat/{kind}/{id}");
        let mut doc: Value = match record {
            Some(r) => serde_json::from_slice(&self.archive_open(&aad, &r.envelope)?)
                .map_err(|_| Error::Unavailable)?,
            None => json!({}),
        };
        let obj = doc.as_object_mut().ok_or(Error::Unavailable)?;
        obj.extend(fields.as_object().ok_or(Error::Unavailable)?.clone());
        obj.insert("id".into(), id.clone().into());
        obj.insert("provider_type".into(), "wechat".into());
        obj.insert("provider_key".into(), "wechat-main".into());
        let mut merged = obj
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        merged.extend(metadata.as_object().ok_or(Error::Unavailable)?.clone());
        obj.insert("metadata".into(), Value::Object(merged));
        let envelope = self.archive_seal(
            &aad,
            &serde_json::to_vec(&doc).map_err(|_| Error::Unavailable)?,
        )?;
        Ok((id, envelope, doc))
    }

    // Caller holds a write transaction across resolution, repair and pending-session changes.
    pub(super) async fn repair_wechat_identity(
        &self,
        db: &mut SqliteConnection,
        p: &Profile,
        rows: &Matches,
        user: &str,
        display_name: Option<&str>,
        avatar_url: Option<&str>,
    ) -> Result<(), Error> {
        rows.check_target(user)?;
        let existing = rows.subjects.first().or_else(|| rows.legacy.first());
        let metadata = serde_json::to_value(p).map_err(|_| Error::Unavailable)?;
        let mut identity_metadata = metadata.clone();
        if let Some(name) = display_name {
            identity_metadata["display_name"] = name.into();
        }
        if let Some(url) = avatar_url {
            identity_metadata["avatar_url"] = url.into();
        }
        let (id, envelope, document) = self.wechat_document(
            "identity",
            existing,
            json!({"provider_subject":p.subject,"user_id":user}),
            &identity_metadata,
        )?;
        let meta = &document["metadata"];
        let first = |keys: &[&str]| {
            keys.iter()
                .filter_map(|k| meta[*k].as_str())
                .map(str::trim)
                .find(|s| !s.is_empty())
        };
        let display = first(&[
            "display_name",
            "suggested_display_name",
            "username",
            "name",
            "nickname",
            "email",
        ])
        .unwrap_or(&p.subject);
        let avatar =
            first(&["avatar_url", "suggested_avatar_url", "headimgurl"]).unwrap_or_default();
        sqlx::query("INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash)
            VALUES(?,?,'wechat','wechat-main',?,?,?) ON CONFLICT(identity_id) DO UPDATE SET user_id=excluded.user_id,provider_key=excluded.provider_key,
            display_name_hash=excluded.display_name_hash,avatar_url_hash=excluded.avatar_url_hash,sort_time_us=excluded.sort_time_us")
            .bind(&id).bind(user).bind(document["verified_at"].as_str().and_then(|v|chrono::DateTime::parse_from_rfc3339(v).ok()).map(|v|v.timestamp_micros())
                .unwrap_or_else(||chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros()))
            .bind(Sha256::digest(display).to_vec()).bind(Sha256::digest(avatar).to_vec()).execute(&mut *db).await?;
        sqlx::query("INSERT INTO wechat_oauth_identities(identity_id,provider_key,subject_tag,envelope) VALUES(?,'wechat-main',?,?)
            ON CONFLICT(identity_id) DO UPDATE SET provider_key=excluded.provider_key,subject_tag=excluded.subject_tag,envelope=excluded.envelope")
            .bind(&id).bind(self.wechat_lookup_tag(b"subject",&[&p.subject])).bind(envelope).execute(&mut *db).await?;
        if !p.openid.is_empty() {
            let (cid,envelope,_) = self.wechat_document("channel",rows.channels.first(),json!({"identity_id":id,"channel":p.channel,"channel_app_id":p.channel_app_id,"channel_subject":p.openid}),&metadata)?;
            sqlx::query("INSERT INTO wechat_oauth_channels(channel_id,identity_id,provider_key,channel_tag,envelope) VALUES(?,?,'wechat-main',?,?)
                ON CONFLICT(channel_id) DO UPDATE SET identity_id=excluded.identity_id,provider_key=excluded.provider_key,envelope=excluded.envelope")
                .bind(cid).bind(id).bind(self.wechat_lookup_tag(b"channel",&[&p.channel,&p.channel_app_id,&p.openid])).bind(envelope).execute(db).await?;
        }
        Ok(())
    }
}
