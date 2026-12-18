use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use webauthn_rs_core::proto::{COSEKey, CredentialV3, UserVerificationPolicy};

pub(super) struct Record {
    pub id: String,
    pub owner: String,
    pub legacy: bool,
    pub key: Credential,
    warning: bool,
}

#[derive(Deserialize)]
struct Archive<'a> {
    identifier: &'a str,
    #[serde(borrow)]
    credential_data: GoCredential<'a>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoCredential<'a> {
    id: &'a str,
    public_key: &'a str,
    flags: Flags,
    authenticator: Authenticator,
}
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
struct Flags {
    user_verified: bool,
    backup_eligible: bool,
    backup_state: bool,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Authenticator {
    sign_count: u32,
    clone_warning: bool,
}

fn legacy_key(raw: &[u8], id: &[u8]) -> Result<(Credential, bool), Error> {
    let row: Archive = serde_json::from_slice(raw).map_err(|_| Error::PasskeyVerification)?;
    let data = row.credential_data;
    let stored = STANDARD
        .decode(data.id)
        .map_err(|_| Error::PasskeyVerification)?;
    if stored != id || hex::decode(row.identifier).ok().as_deref() != Some(id) {
        return Err(Error::PasskeyVerification);
    }
    let encoded = STANDARD
        .decode(data.public_key)
        .map_err(|_| Error::PasskeyVerification)?;
    let cbor: serde_cbor_2::Value =
        serde_cbor_2::from_slice(&encoded).map_err(|_| Error::PasskeyVerification)?;
    let mut key: Credential = CredentialV3 {
        cred_id: stored,
        cred: COSEKey::try_from(&cbor).map_err(|_| Error::PasskeyVerification)?,
        counter: data.authenticator.sign_count,
        verified: data.flags.user_verified,
        registration_policy: UserVerificationPolicy::Required,
    }
    .into();
    key.backup_eligible = data.flags.backup_eligible;
    key.backup_state = data.flags.backup_state;
    Ok((key, data.authenticator.clone_warning))
}

impl Store {
    pub(super) async fn assertion_record(
        &self,
        db: &mut SqliteConnection,
        raw_id: &[u8],
        handle: &[u8],
    ) -> Result<Record, Error> {
        let lookup = self.passkey_lookup("credential", raw_id);
        let native: Option<(String, String, Vec<u8>, bool)> = sqlx::query_as(
            "SELECT id,user_id,envelope,clone_warning FROM passkey_credentials WHERE lookup=?",
        )
        .bind(&lookup)
        .fetch_optional(&mut *db)
        .await?;
        let record = if let Some((id, owner, envelope, warning)) = native {
            let opened =
                self.archive_open(&format!("native:credential:{owner}:{id}"), &envelope)?;
            let key: Credential =
                serde_json::from_slice(&opened).map_err(|_| Error::PasskeyVerification)?;
            Record {
                id,
                owner,
                key,
                warning,
                legacy: false,
            }
        } else {
            let (id,owner,source,envelope):(String,String,String,Vec<u8>)=sqlx::query_as(
                "SELECT c.id,c.user_id,m.source_id,c.envelope FROM legacy_passkey_archive c
                 JOIN legacy_passkey_manifest m ON m.singleton=1 LEFT JOIN passkey_management p ON p.id=c.id
                 WHERE c.kind='credential' AND c.lookup=? AND coalesce(p.revoked,0)=0")
                .bind(&lookup).fetch_optional(&mut *db).await?.ok_or(Error::PasskeyVerification)?;
            let opened = self.archive_open(
                &format!("v1:{source}:passkey:credential:{owner}:{id}"),
                &envelope,
            )?;
            let (mut key, mut warning) = legacy_key(&opened, raw_id)?;
            if let Some((counter, backup, flag)) = sqlx::query_as::<_, (u32, bool, bool)>(
                "SELECT counter,backup,clone_warning FROM legacy_passkey_login_state WHERE id=?",
            )
            .bind(&id)
            .fetch_optional(&mut *db)
            .await?
            {
                key.counter = counter;
                key.backup_state = backup;
                warning = flag;
            }
            Record {
                id,
                owner,
                key,
                warning,
                legacy: true,
            }
        };
        if record.key.cred_id.as_slice() != raw_id
            || handle.is_empty()
            || self.existing_handle(db, &record.owner).await?.as_deref() != Some(handle)
        {
            return Err(Error::PasskeyVerification);
        }
        Ok(record)
    }

    pub(super) async fn update_assertion_record(
        &self,
        db: &mut SqliteConnection,
        mut record: Record,
        result: &AuthenticationResult,
    ) -> Result<(), Error> {
        let count = result.counter();
        record.warning |= count <= record.key.counter && (count != 0 || record.key.counter != 0);
        record.key.counter = record.key.counter.max(count);
        record.key.backup_state = result.backup_state();
        record.key.user_verified = result.user_verified();
        if record.legacy {
            sqlx::query("INSERT INTO legacy_passkey_login_state(id,counter,backup,clone_warning,last_used_at)
                VALUES(?,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(id) DO UPDATE SET counter=excluded.counter,
                backup=excluded.backup,clone_warning=excluded.clone_warning,last_used_at=excluded.last_used_at")
                .bind(record.id).bind(record.key.counter).bind(record.key.backup_state).bind(record.warning).execute(db).await?;
        } else {
            let raw =
                Zeroizing::new(serde_json::to_vec(&record.key).map_err(|_| Error::Unavailable)?);
            let blob = self.archive_seal(
                &format!("native:credential:{}:{}", record.owner, record.id),
                &raw,
            )?;
            sqlx::query("UPDATE passkey_credentials SET envelope=?,backup=?,clone_warning=?,last_used_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
                .bind(blob).bind(record.key.backup_state).bind(record.warning).bind(record.id).execute(db).await?;
        }
        Ok(())
    }
}
