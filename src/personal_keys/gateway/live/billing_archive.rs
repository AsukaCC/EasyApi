//! Archive the inputs for a source call that is still financially unresolved.
use crate::Store;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sqlx::{Connection, SqliteConnection};
use uuid::Uuid;

impl Store {
    pub async fn archive_live_billing_input(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        body: &[u8],
    ) -> Result<()> {
        #[derive(Deserialize)]
        struct Index<'a> {
            call_hash: &'a str,
            key_id: Uuid,
            source_account_id: Uuid,
            receipt_state: &'a str,
        }
        let index: Index = serde_json::from_slice(body)
            .ok()
            .context("invalid Live billing input")?;
        let hash: [u8; 32] = hex::decode(index.call_hash)
            .ok()
            .and_then(|v| v.try_into().ok())
            .context("invalid Live call digest")?;
        let aad = format!("live-billing/{source}/{}", index.call_hash);
        let sealed = self
            .archive_seal(&aad, body)
            .map_err(|_| anyhow::anyhow!("cannot seal Live billing input"))?;
        let tag = self.billing_request_tag(index.call_hash);
        let source = source.to_string();
        let key = index.key_id.to_string();
        let account = index.source_account_id.to_string();
        let mut tx = db.begin().await?;
        sqlx::query("INSERT INTO legacy_live_billing_inputs(source_id,call_hash,key_id,source_account_id,request_tag,receipt_state,envelope)
            VALUES(?,?,?,?,?,?,?) ON CONFLICT(source_id,call_hash) DO NOTHING")
            .bind(&source).bind(hash.as_slice()).bind(&key).bind(&account).bind(&tag)
            .bind(index.receipt_state).bind(sealed).execute(&mut *tx).await?;
        let stored: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM legacy_live_billing_inputs
            WHERE source_id=? AND call_hash=? AND key_id=? AND source_account_id=? AND request_tag=? AND receipt_state=?")
            .bind(source).bind(hash.as_slice()).bind(key).bind(account).bind(tag).bind(index.receipt_state)
            .fetch_optional(&mut *tx).await?.context("Live billing input identity or receipt state differs")?;
        let saved = self
            .archive_open(&aad, &stored)
            .map_err(|_| anyhow::anyhow!("cannot verify Live billing input"))?;
        ensure!(
            saved.as_slice() == body,
            "Live billing input readback differs"
        );
        tx.commit().await?;
        Ok(())
    }
}
