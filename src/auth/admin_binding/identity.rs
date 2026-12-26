use super::*;

impl Binding<'_> {
    async fn identities(&self, db: &mut SqliteConnection) -> Result<Vec<Record>> {
        let tag = self
            .store
            .wechat_lookup_tag(b"admin/email", &[self.key, self.subject]);
        let rows=sqlx::query_as("SELECT p.identity_id AS id,p.user_id AS owner,d.envelope,p.sort_time AS stamp,NULL AS email_source
                    FROM email_identity_documents d JOIN profile_email_identities p USING(identity_id) WHERE d.lookup_tag=?
                    UNION ALL SELECT l.identity_id,l.user_id,NULL,l.verified_at,l.source FROM email_login_identities l
                    WHERE ?='email' AND l.subject=? AND NOT EXISTS(SELECT 1 FROM email_identity_documents d WHERE d.identity_id=l.identity_id)")
                    .bind(tag).bind(self.key).bind(self.subject).fetch_all(db).await?;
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
        self.write_email(db, id, &doc, blob).await?;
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
