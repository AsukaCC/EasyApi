//! Import-only archive, never accepted for authentication.
use crate::Store;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

impl Store {
    fn passkey_lookup(&self, kind: &str, id: &[u8]) -> Vec<u8> {
        let mut index =
            Hmac::<Sha256>::new_from_slice(&self.1.passkey_index).expect("fixed length key");
        index.update(format!("passkey:{kind}:lookup").as_bytes());
        index.update(id);
        index.finalize().into_bytes().to_vec()
    }
    pub async fn import_passkey_archive(
        &self,
        db: &mut SqliteConnection,
        source: &str,
        kind: &str,
        raw: &[u8],
    ) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        #[derive(Deserialize)]
        struct Header<'a> {
            id: &'a str,
            user_id: &'a str,
            identifier: &'a str,
        }
        let row: Header = serde_json::from_slice(raw).context("invalid passkey snapshot row")?;
        let identifier =
            Zeroizing::new(hex::decode(row.identifier).context("invalid passkey identifier")?);
        let tag = self.passkey_lookup(kind, &identifier);
        let aad = format!("v1:{source}:passkey:{kind}:{}:{}", row.user_id, row.id);
        let envelope = self
            .archive_seal(&aad, raw)
            .map_err(|_| anyhow::anyhow!("cannot encrypt passkey archive"))?;
        let (id,owner,lookup,stored):(String,String,Vec<u8>,Vec<u8>)=sqlx::query_as(
            "INSERT INTO legacy_passkey_archive(kind,id,user_id,lookup,envelope) VALUES(?,?,?,?,?) RETURNING id,user_id,lookup,envelope")
            .bind(kind).bind(row.id).bind(row.user_id).bind(tag.as_slice()).bind(envelope).fetch_one(db).await.context("cannot install passkey archive")?;
        let opened = self
            .archive_open(&aad, &stored)
            .map_err(|_| anyhow::anyhow!("cannot verify passkey envelope"))?;
        ensure!(
            id == row.id
                && owner == row.user_id
                && lookup == tag.as_slice()
                && opened.as_slice() == raw,
            "passkey snapshot readback mismatch"
        );
        Ok(())
    }
}
