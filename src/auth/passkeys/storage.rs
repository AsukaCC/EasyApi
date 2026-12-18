use crate::{Store, auth::Error};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;
use sqlx::SqliteConnection;
use webauthn_rs_core::proto::{Credential, CredentialID};

impl Store {
    pub(super) fn passkey_lookup(&self, kind: &str, id: &[u8]) -> Vec<u8> {
        let mut index =
            Hmac::<Sha256>::new_from_slice(&self.1.passkey_index).expect("fixed length key");
        index.update(format!("passkey:{kind}:lookup").as_bytes());
        index.update(id);
        index.finalize().into_bytes().to_vec()
    }

    fn archived_identifier(
        &self,
        source: &str,
        kind: &str,
        owner: &str,
        id: &str,
        envelope: &[u8],
    ) -> Result<Vec<u8>, Error> {
        #[derive(Deserialize)]
        struct Header<'a> {
            identifier: &'a str,
        }
        let raw = self.archive_open(
            &format!("v1:{source}:passkey:{kind}:{owner}:{id}"),
            envelope,
        )?;
        let header: Header = serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)?;
        hex::decode(header.identifier).map_err(|_| Error::Unavailable)
    }

    pub(super) async fn existing_handle(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
    ) -> Result<Option<Vec<u8>>, Error> {
        let legacy:Option<(String,Vec<u8>)>=sqlx::query_as("SELECT m.source_id,h.envelope FROM legacy_passkey_archive h JOIN legacy_passkey_manifest m ON m.singleton=1 WHERE h.kind='handle' AND h.user_id=?")
            .bind(owner).fetch_optional(&mut *db).await?;
        if let Some((source, envelope)) = legacy {
            return self
                .archived_identifier(&source, "handle", owner, owner, &envelope)
                .map(Some);
        }
        let aad = format!("native:handle:{owner}");
        if let Some(blob) =
            sqlx::query_scalar::<_, Vec<u8>>("SELECT envelope FROM passkey_handles WHERE user_id=?")
                .bind(owner)
                .fetch_optional(&mut *db)
                .await?
        {
            return Ok(Some(self.archive_open(&aad, &blob)?.to_vec()));
        }
        Ok(None)
    }

    pub(super) async fn registration_handle(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
    ) -> Result<Vec<u8>, Error> {
        if let Some(handle) = self.existing_handle(db, owner).await? {
            return Ok(handle);
        }
        let aad = format!("native:handle:{owner}");
        let mut handle = vec![0; 32];
        getrandom::fill(&mut handle).map_err(|_| Error::Unavailable)?;
        sqlx::query("INSERT INTO passkey_handles(user_id,envelope) VALUES(?,?)")
            .bind(owner)
            .bind(self.archive_seal(&aad, &handle)?)
            .execute(db)
            .await?;
        Ok(handle)
    }

    pub(super) async fn registration_exclusions(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
    ) -> Result<Vec<CredentialID>, Error> {
        let mut ids = Vec::new();
        let legacy:Vec<(String,String,Vec<u8>)>=sqlx::query_as("SELECT m.source_id,c.id,c.envelope FROM legacy_passkey_archive c JOIN legacy_passkey_manifest m ON m.singleton=1 LEFT JOIN passkey_management p ON p.id=c.id WHERE c.kind='credential' AND c.user_id=? AND coalesce(p.revoked,0)=0").bind(owner).fetch_all(&mut *db).await?;
        for (source, id, blob) in legacy {
            ids.push(
                self.archived_identifier(&source, "credential", owner, &id, &blob)?
                    .into(),
            );
        }
        let native: Vec<(String, Vec<u8>)> =
            sqlx::query_as("SELECT id,envelope FROM passkey_credentials WHERE user_id=?")
                .bind(owner)
                .fetch_all(db)
                .await?;
        for (id, blob) in native {
            let raw = self.archive_open(&format!("native:credential:{owner}:{id}"), &blob)?;
            let key: Credential = serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)?;
            ids.push(key.cred_id);
        }
        Ok(ids)
    }
}
