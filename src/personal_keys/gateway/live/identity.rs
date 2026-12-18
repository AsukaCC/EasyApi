//! Look up the sideband grant in the same SQLite snapshot as key authorization.
use super::{Result, usage};
use sha2::{Digest, Sha256};

const CLOSED_RETENTION_MS: i64 = 24 * 60 * 60_000;

pub(super) enum Access {
    Missing,
    Foreign,
    Owned,
}

pub(super) async fn lookup(auth: &mut usage::Authorized, call_id: &str) -> Result<Access> {
    let now = auth.now.timestamp_millis();
    // The fixed version retains the open mapping five minutes past the media
    // deadline. Closing starts a separate 24-hour ownership retention window.
    let record: Option<(bool, bool)> = sqlx::query_as(
        "SELECT key_id=? AND user_id=? AND group_id IS ?, closed_ms IS NOT NULL
         FROM live_call_identities WHERE call_hash=? AND
         ((closed_ms IS NULL AND coalesce(source_mapping_until_ms,ended_mapping_until_ms,expires_ms+300000)>?) OR closed_ms>?)",
    )
    .bind(&auth.row.id)
    .bind(&auth.row.user_id)
    .bind(&auth.row.group_id)
    .bind(Sha256::digest(call_id.as_bytes()).as_slice())
    .bind(now)
    .bind(now - CLOSED_RETENTION_MS)
    .fetch_optional(&mut *auth.tx)
    .await?;
    Ok(match record {
        Some((false, _)) => Access::Foreign,
        Some((true, false)) => Access::Owned,
        None | Some((true, true)) => Access::Missing,
    })
}

impl crate::Store {
    /// Remove expired, transient Live state in bounded batches. Open calls can
    /// still need settlement, even when their media deadline is in the past.
    pub async fn expire_live_records(&self) -> std::result::Result<(), sqlx::Error> {
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis();
        let retained_since = now - CLOSED_RETENTION_MS;
        let due: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM live_imported_slots WHERE until_ms<=?)
                OR EXISTS(SELECT 1 FROM live_call_identities WHERE closed_ms<=?)",
        )
        .bind(now)
        .bind(retained_since)
        .fetch_one(&self.0)
        .await?;
        if due {
            let mut tx = self.0.begin().await?;
            sqlx::query(
                "DELETE FROM live_imported_slots WHERE (dimension,principal_id,lease_hash) IN
                    (SELECT dimension,principal_id,lease_hash FROM live_imported_slots
                     WHERE until_ms<=? ORDER BY until_ms LIMIT 256)",
            )
            .bind(now)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM live_call_identities WHERE call_hash IN
                    (SELECT call_hash FROM live_call_identities
                     WHERE closed_ms<=? ORDER BY closed_ms LIMIT 256)",
            )
            .bind(retained_since)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }
        Ok(())
    }
}
