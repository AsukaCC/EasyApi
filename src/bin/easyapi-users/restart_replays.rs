use super::{archive::open_copy, cleanup_replays::Confirmation, stage::Stage};
use anyhow::{Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::path::Path;

fn keyed_id(id: &str) -> bool {
    id.strip_prefix("sysop-")
        .is_some_and(|s| s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn restart_id(response: Option<&str>) -> Option<String> {
    let value: Value = serde_json::from_str(response?).ok()?;
    let id = value["operation_id"].as_str()?;
    (value["message"] == "Service restart initiated" && keyed_id(id)).then(|| id.to_owned())
}

impl Stage {
    pub(super) async fn collect_restart_replays(&mut self, pg: &mut PgConnection) -> Result<i64> {
        let count = self
            .collect_keyed_replays(
                pg,
                "restart-replay",
                "admin.system.restart",
                easyapi::Store::legacy_restart_namespace,
            )
            .await?;
        let lock:Option<(String,i64)> = sqlx::query_as("SELECT request_fingerprint,(extract(epoch FROM locked_until)*1000000)::bigint
            FROM public.idempotency_records WHERE scope='admin.system.operations.global_lock' AND idempotency_key_hash=$1
            AND status='processing' AND locked_until>transaction_timestamp()")
            .bind(hex::encode(Sha256::digest(b"global-system-operation-lock"))).fetch_optional(pg).await?;
        // Older unkeyed rollback IDs may embed arbitrary target text. Retain the deadline independently.
        let lock = lock.map(|(id, until)| (if keyed_id(&id) { id } else { String::new() }, until));
        self.write_frame("system-restart-lock", &serde_json::to_vec(&lock)?)?;
        Ok(count)
    }

    pub(super) async fn install_restart_replays(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("restart-replay-count")?
                .as_slice()
                .try_into()?,
        );
        let lock: Option<(String, i64)> =
            serde_json::from_slice(&self.read_frame("system-restart-lock")?)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(source == self.source, "restart receipt source mismatch");
        for n in 0..count {
            let row: Confirmation =
                serde_json::from_slice(&self.read_document(&format!("restart-replay:{n}"))?)
                    .map_err(|_| anyhow::anyhow!("invalid staged restart receipt"))?;
            let id = restart_id(row.response.as_deref());
            sqlx::query("INSERT INTO system_restart_receipts(scope,key_hash,fingerprint,status,operation_id,locked_us,expires_us)
                VALUES(?,?,?,?,?,?,?)")
                .bind(&row.scope).bind(&row.key_hash).bind(&row.fingerprint).bind(&row.status).bind(&id)
                .bind(row.locked_us).bind(row.expires_us).execute(&mut *tx).await?;
            let matches:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM system_restart_receipts WHERE scope=? AND key_hash=?
                AND fingerprint=? AND status=? AND operation_id IS ? AND locked_us IS ? AND expires_us=?)")
                .bind(&row.scope).bind(&row.key_hash).bind(&row.fingerprint).bind(&row.status).bind(&id)
                .bind(row.locked_us).bind(row.expires_us).fetch_one(&mut *tx).await?;
            ensure!(matches, "restart receipt reconciliation failed");
        }
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM system_restart_receipts")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(saved == count, "candidate restart receipt count mismatch");
        if let Some((id, until)) = lock {
            let locked: bool = sqlx::query_scalar(
                "UPDATE system_operation_state SET lock_owner=?1,locked_us=?2 WHERE singleton=1
                RETURNING lock_owner=?1 AND locked_us=?2 AND restart_generation=0",
            )
            .bind(id)
            .bind(until)
            .fetch_one(&mut *tx)
            .await?;
            ensure!(locked, "system operation lock reconciliation failed");
        }
        sqlx::query(
            "INSERT INTO legacy_restart_manifest(singleton,source_id,receipts) VALUES(1,?,?)",
        )
        .bind(source)
        .bind(count)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
