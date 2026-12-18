use super::{Error, Reply, Result, admin};
use crate::Store;
#[cfg(feature = "legacy-postgres")]
use serde_json::Value;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

const SCOPE: &str = "admin.groups.duplicate";
fn binding(scope: &str, key: &str, fp: &str) -> String {
    format!("group-duplicate/v1/{scope}/{key}/{fp}")
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn protect_group_duplicate_receipt(
        &self,
        scope: &str,
        key: &str,
        fp: &str,
        raw: &str,
    ) -> anyhow::Result<Option<Vec<u8>>> {
        if raw.len() > 65536 {
            return Ok(None);
        }
        let raw = if raw.trim().is_empty() { "{}" } else { raw };
        let Ok(group) = serde_json::from_str::<Value>(raw) else {
            return Ok(None);
        };
        if group != json!({})
            && (group
                .get("id")
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
                .is_none()
                || !group["name"].is_string()
                || !group["platform"].is_string()
                || group["status"] != "inactive")
        {
            return Ok(None);
        }
        let Some(body) =
            super::cached_response(&group).map_err(|_| anyhow::anyhow!("invalid group receipt"))?
        else {
            return Ok(None);
        };
        let aad = binding(scope, key, fp);
        let sealed = self
            .archive_seal(&aad, body.as_bytes())
            .map_err(|_| anyhow::anyhow!("cannot protect group receipt"))?;
        let read = self
            .archive_open(&aad, &sealed)
            .map_err(|_| anyhow::anyhow!("cannot read protected group receipt"))?;
        anyhow::ensure!(
            read.as_slice() == body.as_bytes(),
            "group receipt readback differs"
        );
        Ok(Some(sealed))
    }
}

#[derive(sqlx::FromRow)]
struct Receipt {
    fingerprint: String,
    status: String,
    locked_us: Option<i64>,
    envelope: Option<Vec<u8>>,
}

pub(super) async fn replay(
    db: &mut SqliteConnection,
    store: &Store,
    actor: &str,
    source: &str,
    key: &str,
    prior: Option<&str>,
) -> Result<Option<Reply>> {
    let scoped = actor.starts_with("admin-key:");
    let scope = if scoped {
        format!(
            "scoped-admin:{}",
            hex::encode(Sha256::digest(format!("{SCOPE}\0{actor}")))
        )
    } else {
        SCOPE.to_owned()
    };
    let hash = hex::encode(Sha256::digest(key));
    let payload = json!({"group_id":source});
    let fingerprint = hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/groups/:id/duplicate\n{actor}\n{payload}"
    )));
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let old:Option<Receipt> = sqlx::query_as("SELECT fingerprint,status,locked_us,envelope FROM legacy_group_duplicate_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
        .bind(&scope).bind(&hash).bind(now).fetch_optional(&mut *db).await?;
    let recovery = match old {
        Some(row) => {
            if row.fingerprint != fingerprint {
                return Err(Error::KeyConflict);
            }
            let retry_after = row
                .locked_us
                .map(|until| (until.saturating_sub(now) / 1_000_000).max(1));
            match row.status.as_str() {
                "succeeded" => {
                    if let Some(blob) = row.envelope {
                        let bytes = store
                            .archive_open(&binding(&scope, &hash, &fingerprint), &blob)
                            .map_err(|_| Error::DuplicateReceiptUnavailable)?;
                        return Ok(Some((
                            serde_json::from_slice(&bytes)?,
                            Some("x-idempotency-replayed"),
                        )));
                    }
                    Error::DuplicateReceiptUnavailable
                }
                "failed_retryable" if row.locked_us.is_some_and(|until| until > now) => {
                    return Err(Error::DuplicateWait {
                        processing: false,
                        retry_after,
                    });
                }
                "failed_retryable" => return Ok(None),
                "processing" => Error::DuplicateWait {
                    processing: true,
                    retry_after,
                },
                _ => return Err(Error::DuplicateReceiptUnavailable),
            }
        }
        // Candidates built before 0384 can still identify a scoped confirmation.
        None if scoped => {
            let saved:Option<String> = sqlx::query_scalar("SELECT fingerprint FROM legacy_scoped_admin_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
                .bind(&scope).bind(&hash).bind(now).fetch_optional(&mut *db).await?;
            let Some(saved) = saved else { return Ok(None) };
            if saved != fingerprint {
                return Err(Error::KeyConflict);
            }
            Error::DuplicateReceiptUnavailable
        }
        None => return Ok(None),
    };
    let id = prior.ok_or(recovery)?;
    Ok(Some((
        admin::by_id(db, id).await?,
        Some("x-idempotency-recovered"),
    )))
}
