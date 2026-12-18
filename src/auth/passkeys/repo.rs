use crate::{
    Store,
    auth::{Claims, Error, repo::backend_restricts},
};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
#[cfg(feature = "legacy-postgres")]
use zeroize::Zeroizing;

#[derive(Serialize)]
pub(super) struct Summary {
    id: String,
    name: String,
    created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_used_at: Option<DateTime<Utc>>,
    backup: bool,
}

#[derive(Deserialize)]
struct Archived {
    name: String,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
    credential_data: Credential,
}
#[derive(Deserialize)]
struct Credential {
    #[serde(default)]
    flags: Flags,
}
#[derive(Deserialize, Default)]
struct Flags {
    #[serde(default, rename = "backupState")]
    backup: bool,
}

impl Store {
    #[cfg(feature = "legacy-postgres")]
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

    pub(super) async fn passkey_list(
        &self,
        conn: &mut SqliteConnection,
        owner: &str,
    ) -> Result<Vec<Summary>, Error> {
        let mut rows = sqlx::query_as::<_, (String, String, Vec<u8>, Option<String>,Option<bool>,Option<String>)>(
            "SELECT c.id,m.source_id,c.envelope,p.name,s.backup,s.last_used_at FROM legacy_passkey_archive c
             JOIN legacy_passkey_archive h ON h.kind='handle' AND h.user_id=c.user_id
             JOIN legacy_passkey_manifest m ON m.singleton=1
             LEFT JOIN passkey_management p ON p.id=c.id
             LEFT JOIN legacy_passkey_login_state s ON s.id=c.id
             WHERE c.kind='credential' AND c.user_id=? AND coalesce(p.revoked,0)=0",
        )
        .bind(owner)
        .fetch(&mut *conn);
        let mut summaries = Vec::new();
        while let Some((id, source, envelope, name, backup, used)) = rows.try_next().await? {
            let aad = format!("v1:{source}:passkey:credential:{owner}:{id}");
            let raw = self.archive_open(&aad, &envelope)?;
            let archived: Archived =
                serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)?;
            summaries.push(Summary {
                id,
                name: name.unwrap_or(archived.name),
                created_at: archived.created_at,
                last_used_at: used
                    .map(|t| t.parse())
                    .transpose()
                    .map_err(|_| Error::Unavailable)?
                    .or(archived.last_used_at),
                backup: backup.unwrap_or(archived.credential_data.flags.backup),
            });
        }
        drop(rows);
        let native: Vec<(String,String,String,Option<String>,bool)> = sqlx::query_as(
            "SELECT id,name,created_at,last_used_at,backup FROM passkey_credentials WHERE user_id=?")
            .bind(owner).fetch_all(conn).await?;
        for (id, name, created, last_used, backup) in native {
            summaries.push(Summary {
                id,
                name,
                backup,
                created_at: created.parse().map_err(|_| Error::Unavailable)?,
                last_used_at: last_used
                    .map(|v| v.parse())
                    .transpose()
                    .map_err(|_| Error::Unavailable)?,
            });
        }
        summaries.sort_unstable_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(summaries)
    }

    pub(super) async fn change_passkey(
        &self,
        claims: &Claims,
        id: &str,
        name: Option<&str>,
        verified_hash: Option<&str>,
    ) -> Result<(), Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let owner = Self::access_on(&mut tx, claims).await?;
        if backend_restricts(&mut tx, &owner.role).await? {
            return Err(Error::BackendSelfService);
        }
        if verified_hash.is_some_and(|h| h != owner.password_hash) {
            return Err(Error::PasswordIncorrect);
        }
        let native = match name {
            Some(label) => {
                sqlx::query("UPDATE passkey_credentials SET name=? WHERE user_id=? AND id=?")
                    .bind(label)
                    .bind(&owner.id)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?
            }
            None => {
                sqlx::query("DELETE FROM passkey_credentials WHERE user_id=? AND id=?")
                    .bind(&owner.id)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?
            }
        };
        if native.rows_affected() == 1 {
            tx.commit().await?;
            return Ok(());
        }
        let result=sqlx::query("INSERT INTO passkey_management(id,name,revoked)
            SELECT id,?,? FROM legacy_passkey_archive WHERE kind='credential' AND user_id=? AND id=?
            ON CONFLICT(id) DO UPDATE SET name=excluded.name, revoked=excluded.revoked WHERE passkey_management.revoked=0")
            .bind(name).bind(name.is_none()).bind(owner.id).bind(id).execute(&mut *tx).await?;
        if result.rows_affected() == 0 {
            return Err(Error::PasskeyMissing);
        }
        tx.commit().await?;
        Ok(())
    }
}
