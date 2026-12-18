use super::*;
use sha2::{Digest, Sha256};

impl Binding<'_> {
    async fn identities(&self, db: &mut SqliteConnection) -> Result<Vec<Record>> {
        let rows = match self.provider {
            "email" => {
                let tag = self
                    .store
                    .wechat_lookup_tag(b"admin/email", &[self.key, self.subject]);
                sqlx::query_as("SELECT p.identity_id AS id,p.user_id AS owner,d.envelope,p.sort_time AS stamp,NULL AS email_source
                    FROM email_identity_documents d JOIN profile_email_identities p USING(identity_id) WHERE d.lookup_tag=?
                    UNION ALL SELECT l.identity_id,l.user_id,NULL,l.verified_at,l.source FROM email_login_identities l
                    WHERE ?='email' AND l.subject=? AND NOT EXISTS(SELECT 1 FROM email_identity_documents d WHERE d.identity_id=l.identity_id)")
                    .bind(tag).bind(self.key).bind(self.subject).fetch_all(db).await?
            }
            "wechat" => {
                let [main, legacy] = self.wechat_aliases();
                sqlx::query_as("SELECT p.identity_id AS id,p.user_id AS owner,i.envelope,NULL AS stamp FROM wechat_oauth_identities i
                    JOIN profile_identity_sources p USING(identity_id) WHERE i.subject_tag=? AND i.provider_key IN (?,?,?)
                    ORDER BY CASE lower(i.provider_key) WHEN 'wechat-main' THEN 0 WHEN 'wechat' THEN 2 ELSE 1 END")
                    .bind(self.store.wechat_lookup_tag(b"subject",&[self.subject])).bind(self.key).bind(main).bind(legacy).fetch_all(db).await?
            }
            _ => {
                let provider = self.connect_provider();
                let table = match provider {
                    Provider::Oidc => "oidc_oauth_identities",
                    Provider::Dingtalk => "dingtalk_oauth_identities",
                };
                sqlx::query_as(&format!("SELECT p.identity_id AS id,p.user_id AS owner,i.envelope,NULL AS stamp FROM {table} i
                    JOIN profile_identity_sources p USING(identity_id) WHERE i.lookup_tag=?"))
                    .bind(self.store.connect_identity_tag(provider,self.key,self.subject)).fetch_all(db).await?
            }
        };
        Ok(rows)
    }

    pub(super) async fn write_identity(
        &self,
        db: &mut SqliteConnection,
        issuer: Option<&str>,
        metadata: Option<&Metadata>,
    ) -> Result<Value> {
        let rows = self.identities(db).await?;
        if rows.iter().any(|r| r.owner != self.user) {
            return Err(Error::IdentityConflict);
        }
        let mut doc = self.document(
            "identity",
            rows.first(),
            json!({"user_id":self.user,"provider_subject":self.subject,"verified_at":self.now}),
            metadata,
        )?;
        if let Some(issuer) = issuer.map(str::trim).filter(|v| !v.is_empty()) {
            doc["issuer"] = issuer.into();
        }
        let id = doc["id"].as_str().ok_or(Error::Data)?;
        let blob = self.seal("identity", &doc)?;
        if self.provider == "email" {
            return self.write_email(db, id, &doc, blob).await.map(|()| doc);
        }
        let hint = |names: &[&str]| {
            names
                .iter()
                .filter_map(|k| doc["metadata"][k].as_str())
                .map(str::trim)
                .find(|s| !s.is_empty())
        };
        let display = hint(&[
            "display_name",
            "suggested_display_name",
            "username",
            "name",
            "nickname",
            "email",
        ])
        .unwrap_or(self.subject);
        let avatar = hint(&["avatar_url", "suggested_avatar_url", "headimgurl"]).unwrap_or("");
        let time = chrono::DateTime::parse_from_rfc3339(&self.now).map_err(|_| Error::Data)?;
        sqlx::query("INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash)
            VALUES(?,?,?,?,?,?,?) ON CONFLICT(identity_id) DO UPDATE SET provider_key=excluded.provider_key,sort_time_us=excluded.sort_time_us,
            display_name_hash=excluded.display_name_hash,avatar_url_hash=excluded.avatar_url_hash")
            .bind(id).bind(self.user).bind(self.provider).bind(self.canonical_key()).bind(time.timestamp_micros())
            .bind(Sha256::digest(display).to_vec()).bind(Sha256::digest(avatar).to_vec()).execute(&mut *db).await?;
        if self.provider == "wechat" {
            sqlx::query("INSERT INTO wechat_oauth_identities(identity_id,provider_key,subject_tag,envelope) VALUES(?,?,?,?)
                ON CONFLICT(identity_id) DO UPDATE SET provider_key=excluded.provider_key,envelope=excluded.envelope")
                .bind(id).bind(self.canonical_key()).bind(self.store.wechat_lookup_tag(b"subject",&[self.subject])).bind(blob).execute(db).await?;
        } else {
            let provider = self.connect_provider();
            let table = match provider {
                Provider::Oidc => "oidc_oauth_identities",
                Provider::Dingtalk => "dingtalk_oauth_identities",
            };
            sqlx::query(&format!(
                "INSERT INTO {table}(identity_id,lookup_tag,envelope) VALUES(?,?,?)
                ON CONFLICT(identity_id) DO UPDATE SET envelope=excluded.envelope"
            ))
            .bind(id)
            .bind(
                self.store
                    .connect_identity_tag(provider, self.key, self.subject),
            )
            .bind(blob)
            .execute(db)
            .await?;
        }
        Ok(doc)
    }

    async fn write_email(
        &self,
        db: &mut SqliteConnection,
        id: &str,
        doc: &Value,
        blob: Vec<u8>,
    ) -> Result<()> {
        let login = self.key == "email";
        sqlx::query("INSERT INTO profile_email_identities(identity_id,user_id,provider_key,subject,display_email,verified_at,sort_time,login_identity)
            VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(identity_id) DO UPDATE SET display_email=excluded.display_email,verified_at=excluded.verified_at,sort_time=excluded.sort_time")
            .bind(id).bind(self.user).bind(self.key).bind(self.subject).bind(doc["metadata"]["email"].as_str().unwrap_or("").trim())
            .bind(&self.now).bind(&self.now).bind(login).execute(&mut *db).await?;
        sqlx::query("INSERT INTO email_identity_documents(identity_id,lookup_tag,envelope) VALUES(?,?,?) ON CONFLICT(identity_id) DO UPDATE SET envelope=excluded.envelope")
            .bind(id).bind(self.store.wechat_lookup_tag(b"admin/email",&[self.key,self.subject])).bind(blob).execute(&mut *db).await?;
        let source = doc["metadata"]["source"].as_str().unwrap_or("").trim();
        let evidence = matches!(
            source,
            "auth_service_dual_write" | "auth_service_login_backfill" | "auth_service_email_bind"
        );
        if login {
            sqlx::query("INSERT INTO email_login_identities(subject,user_id,identity_id,verified_at,source) VALUES(?,?,?,?,?) ON CONFLICT(identity_id)
                DO UPDATE SET verified_at=excluded.verified_at,source=excluded.source")
                .bind(self.subject).bind(self.user).bind(id).bind(&self.now).bind(if evidence {source} else {"admin_bind"}).execute(db).await?;
        } else if evidence {
            sqlx::query(
                "INSERT OR IGNORE INTO profile_email_binding_evidence(identity_id) VALUES(?)",
            )
            .bind(id)
            .execute(db)
            .await?;
        } else {
            sqlx::query("DELETE FROM profile_email_binding_evidence WHERE identity_id=?")
                .bind(id)
                .execute(db)
                .await?;
        }
        Ok(())
    }
}
