use super::{
    Creation, Error, RECEIPT_FAILURE, Result, SqliteConnection, StatusCode, Store, Value, crypto,
};

pub(crate) struct Receipt {
    tag: Vec<u8>,
    aad: String,
    fingerprint: Vec<u8>,
    now: i64,
}

impl Receipt {
    pub(crate) async fn prepare(
        store: &Store,
        db: &mut SqliteConnection,
        owner: &str,
        key: &str,
        resource: Creation,
        input: &str,
    ) -> Result<(Self, Option<Value>)> {
        let (scope, prefix) = match resource {
            Creation::RedeemGeneration { .. } => ("admin.redeem_codes.generate", "redeem-generate"),
            Creation::UsageCleanup { .. } => ("admin.usage.cleanup_tasks.create", "usage-cleanup"),
            Creation::RedeemTarget { .. } => {
                ("admin.redeem_codes.create_and_redeem", "redeem-target")
            }
            Creation::Proxy => ("admin.proxies.create", "proxy-create"),
            Creation::Account { .. } => ("admin.accounts.create", "account-create"),
            Creation::AccountDuplicate { .. } => ("admin.accounts.duplicate", "account-duplicate"),
            Creation::ScopedCodexImport => (
                "scoped.accounts.import_codex_session",
                "scoped-codex-import",
            ),
            Creation::CodexImport => ("admin.accounts.import_codex_session", "codex-import"),
            Creation::AccountBatch { .. } => {
                ("admin.accounts.batch_create", "account-batch-create")
            }
        };
        let key_label = format!("{scope}/key");
        let shared_tag = crypto::tag(&store.1, key_label.as_bytes(), &[key]);
        let account_creation = matches!(
            resource,
            Creation::Account { .. } | Creation::AccountBatch { .. }
        );
        let mut tag = match resource {
            Creation::Account { scoped } | Creation::AccountBatch { scoped } => {
                // Sessions and the legacy global admin key share the upstream operation namespace.
                let namespace = if scoped { owner } else { "admin" };
                crypto::tag(&store.1, key_label.as_bytes(), &[namespace, key])
            }
            Creation::ScopedCodexImport
            | Creation::AccountDuplicate { scoped: true }
            | Creation::RedeemGeneration { scoped: true }
            | Creation::UsageCleanup { scoped: true }
            | Creation::RedeemTarget { scoped: true } => {
                crypto::tag(&store.1, key_label.as_bytes(), &[owner, key])
            }
            _ => shared_tag.clone(),
        };
        let fingerprint = crypto::tag(
            &store.1,
            format!("{scope}/request").as_bytes(),
            &[owner, input],
        );
        let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&mut *db)
            .await
            .map_err(|_| RECEIPT_FAILURE)?;
        sqlx::query("DELETE FROM proxy_create_receipts WHERE expires_at<=?")
            .bind(now)
            .execute(&mut *db)
            .await
            .map_err(|_| RECEIPT_FAILURE)?;
        // Older account receipts did not record whether the administrator used a session
        // or one of their management keys. Never replay or repeat an ambiguous live write.
        if account_creation
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM proxy_create_receipts WHERE key_tag=?)",
            )
            .bind(&shared_tag)
            .fetch_one(&mut *db)
            .await
            .map_err(|_| RECEIPT_FAILURE)?
        {
            // Management key deletion is a soft delete. If the owner has never had
            // one, their matching fingerprint still identifies an unrestricted write.
            let unrestricted = matches!(
                resource,
                Creation::Account { scoped: false } | Creation::AccountBatch { scoped: false }
            );
            if !unrestricted
                || sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM scoped_admin_api_keys WHERE created_by=?)",
                )
                .bind(owner)
                .fetch_one(&mut *db)
                .await
                .map_err(|_| RECEIPT_FAILURE)?
            {
                return Err(RECEIPT_FAILURE);
            }
            tag = shared_tag;
        }
        let aad = format!("{prefix}/{}", hex::encode(&tag));
        let prior = sqlx::query_as::<_,(Vec<u8>,Option<Vec<u8>>,i64)>(
            "SELECT fingerprint,sealed_response,retry_at FROM proxy_create_receipts WHERE key_tag=?"
        ).bind(&tag).fetch_optional(&mut *db).await.map_err(|_| RECEIPT_FAILURE)?;
        let receipt = Self {
            tag,
            aad,
            fingerprint,
            now,
        };
        if let Some((old, response, retry_at)) = prior {
            if old != receipt.fingerprint {
                return Err(Error::ProxyFailure(
                    StatusCode::CONFLICT,
                    "IDEMPOTENCY_KEY_CONFLICT",
                    "idempotency key reused with different payload",
                ));
            }
            if let Some(bytes) = response {
                let data = serde_json::from_slice(
                    &crypto::open_bytes(&store.1, &receipt.aad, &bytes)
                        .map_err(|_| RECEIPT_FAILURE)?,
                )
                .map_err(|_| RECEIPT_FAILURE)?;
                return Ok((receipt, Some(data)));
            }
            if retry_at > now {
                return Err(Error::Backoff(retry_at - now));
            }
        }
        Ok((receipt, None))
    }

    pub(crate) fn key_tag(&self) -> &[u8] {
        &self.tag
    }

    // A provider call can outlive a short receipt TTL. Start the completed
    // response's replay window when the final write is ready to commit.
    pub(crate) async fn finish_after_provider(
        mut self,
        store: &Store,
        db: &mut SqliteConnection,
        data: &Value,
    ) -> Result<()> {
        self.now = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&mut *db)
            .await
            .map_err(|_| RECEIPT_FAILURE)?;
        self.finish(store, db, Some(data)).await
    }

    pub(crate) async fn finish(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        data: Option<&Value>,
    ) -> Result<()> {
        let response = if let Some(data) = data {
            let mut replay = data.clone();
            if let Some(password) = replay.get_mut("password") {
                *password = "***".into();
            }
            let bytes = serde_json::to_vec(&replay).map_err(|_| RECEIPT_FAILURE)?;
            Some(crypto::seal_bytes(&store.1, &self.aad, &bytes).map_err(|_| RECEIPT_FAILURE)?)
        } else {
            None
        };
        let retry_at = if response.is_some() {
            0
        } else {
            self.now
                .saturating_add(store.8.idempotency.failed_retry_backoff_seconds)
        };
        sqlx::query("INSERT INTO proxy_create_receipts VALUES(?,?,?,?,?) ON CONFLICT(key_tag) DO UPDATE SET sealed_response=excluded.sealed_response,retry_at=excluded.retry_at,expires_at=excluded.expires_at")
            .bind(&self.tag).bind(&self.fingerprint).bind(response).bind(retry_at).bind(self.now.saturating_add(store.8.idempotency.default_ttl_seconds)).execute(db).await.map_err(|_| RECEIPT_FAILURE)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn previous_account_receipt_requires_an_attributable_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("state")).await.unwrap();
        let mut db = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let key = "fixture";
        let owner = "fixture-admin";
        let input = "{}";
        let tag = crypto::tag(&store.1, b"admin.accounts.create/key", &[key]);
        let fingerprint = crypto::tag(&store.1, b"admin.accounts.create/request", &[owner, input]);
        let reply = serde_json::json!({"id":"prior-account"});
        let aad = format!("account-create/{}", hex::encode(&tag));
        let sealed = crypto::seal_bytes(&store.1, &aad, &serde_json::to_vec(&reply).unwrap())
            .ok()
            .expect("seal fixture");
        sqlx::query("INSERT INTO proxy_create_receipts VALUES(?,?,?,0,unixepoch()+600)")
            .bind(&tag)
            .bind(fingerprint)
            .bind(sealed)
            .execute(&mut *db)
            .await
            .unwrap();

        let (_, replay) = Receipt::prepare(
            &store,
            &mut db,
            owner,
            key,
            Creation::Account { scoped: false },
            input,
        )
        .await
        .ok()
        .expect("prepare historical receipt");
        assert_eq!(replay, Some(reply));
        assert!(matches!(
            Receipt::prepare(
                &store,
                &mut db,
                "fixture-key-scope",
                key,
                Creation::Account { scoped: true },
                input
            )
            .await,
            Err(Error::ProxyFailure(
                StatusCode::SERVICE_UNAVAILABLE,
                "IDEMPOTENCY_STORE_UNAVAILABLE",
                _
            ))
        ));
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'admin@example.test','synthetic','admin')")
            .bind(owner).execute(&mut *db).await.unwrap();
        sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip,deleted_us)
            VALUES('fixture-key','fixture','','','',0,'[]','{}',?,1,1,'',2)").bind(owner).execute(&mut *db).await.unwrap();
        assert!(matches!(
            Receipt::prepare(
                &store,
                &mut db,
                owner,
                key,
                Creation::Account { scoped: false },
                input
            )
            .await,
            Err(Error::ProxyFailure(
                StatusCode::SERVICE_UNAVAILABLE,
                "IDEMPOTENCY_STORE_UNAVAILABLE",
                _
            ))
        ));
        sqlx::query("UPDATE proxy_create_receipts SET expires_at=unixepoch()-1 WHERE key_tag=?")
            .bind(tag)
            .execute(&mut *db)
            .await
            .unwrap();
        let (_, replay) = Receipt::prepare(
            &store,
            &mut db,
            owner,
            key,
            Creation::Account { scoped: false },
            input,
        )
        .await
        .ok()
        .expect("prepare after expiry");
        assert!(replay.is_none());
    }
}
