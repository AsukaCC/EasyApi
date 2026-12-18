use super::{archive::open_copy, reset_replays::digest, stage::Stage};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, FixedOffset};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;

const RECEIPT: &str = "claude_reset_redeem";
const FENCE: &str = "claude_reset_org_fence";
#[derive(sqlx::FromRow, Deserialize, Serialize)]
struct Row {
    scope: String,
    key_hash: String,
    fingerprint: String,
    status: String,
    expires_us: i64,
    locked_us: Option<i64>,
    response: Option<String>,
}
#[derive(Deserialize)]
struct Marker {
    #[serde(rename = "operation", alias = "Operation")]
    operation: String,
    #[serde(rename = "outcome", alias = "Outcome")]
    outcome: String,
    #[serde(default, rename = "reason", alias = "Reason")]
    reason: String,
    #[serde(rename = "at", alias = "At")]
    at: DateTime<FixedOffset>,
}
impl Stage {
    pub(super) async fn collect_claude_resets(&mut self, pg: &mut PgConnection) -> Result<i64> {
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM public.idempotency_records WHERE scope IN ($1,$2) AND expires_at>transaction_timestamp()")
            .bind(RECEIPT).bind(FENCE).fetch_one(&mut *pg).await?;
        self.write_frame("claude-reset-count", &count.to_be_bytes())?;
        let mut rows=sqlx::query_as::<_,Row>("SELECT scope,idempotency_key_hash AS key_hash,request_fingerprint AS fingerprint,status,
            (extract(epoch FROM expires_at)*1000000)::bigint AS expires_us,(extract(epoch FROM locked_until)*1000000)::bigint AS locked_us,
            CASE WHEN scope=$2 OR (status='succeeded' AND response_status=200) THEN response_body END AS response
            FROM public.idempotency_records WHERE scope IN ($1,$2) AND expires_at>transaction_timestamp() ORDER BY scope,idempotency_key_hash")
            .bind(RECEIPT).bind(FENCE).fetch(pg);
        let mut seen = 0i64;
        while let Some(row) = rows.try_next().await? {
            ensure!(
                digest(&row.key_hash)
                    && digest(&row.fingerprint)
                    && matches!(
                        row.status.as_str(),
                        "succeeded" | "processing" | "failed_retryable"
                    ),
                "invalid Claude reset confirmation"
            );
            if row.scope == FENCE {
                ensure!(
                    row.key_hash == row.fingerprint,
                    "Claude reset organization fingerprint mismatch"
                );
            }
            self.write_document(
                &format!("claude-reset:{seen}"),
                &zeroize::Zeroizing::new(serde_json::to_vec(&row)?),
            )?;
            seen += 1;
        }
        ensure!(seen == count, "Claude reset source count mismatch");
        Ok(count)
    }

    pub(super) async fn install_claude_resets(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("claude-reset-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(source == self.source, "Claude reset source mismatch");
        let mut receipts = 0i64;
        for n in 0..count {
            let row: Row =
                serde_json::from_slice(&self.read_document(&format!("claude-reset:{n}"))?)
                    .context("invalid staged Claude reset record")?;
            if row.scope == RECEIPT {
                let envelope = if row.status == "succeeded" {
                    store.protect_claude_reset_receipt(
                        &row.key_hash,
                        &row.fingerprint,
                        row.response.as_deref().unwrap_or(""),
                    )?
                } else {
                    None
                };
                let saved:bool=sqlx::query_scalar("INSERT INTO claude_reset_receipts(key_hash,fingerprint,status,locked_us,expires_us,envelope) VALUES(?1,?2,?3,?4,?5,?6)
                    RETURNING key_hash=?1 AND fingerprint=?2 AND status=?3 AND locked_us IS ?4 AND expires_us=?5 AND envelope IS ?6")
                    .bind(row.key_hash).bind(row.fingerprint).bind(row.status).bind(row.locked_us).bind(row.expires_us).bind(envelope)
                    .fetch_one(&mut *tx).await?;
                ensure!(saved, "Claude reset receipt readback mismatch");
                receipts += 1;
            } else {
                let (operation, outcome, reason, marked) =
                    match (row.status.as_str(), row.response.as_deref()) {
                        ("processing", None) => (String::new(), "empty".into(), String::new(), 0),
                        ("succeeded", Some(body)) => {
                            let m: Marker = serde_json::from_str(body)
                                .map_err(|_| anyhow::anyhow!("invalid Claude reset fence"))?;
                            ensure!(
                                digest(&m.operation)
                                    && matches!(
                                        m.outcome.as_str(),
                                        "unknown"
                                            | "reset"
                                            | "already_used"
                                            | "not_limited"
                                            | "cooldown"
                                            | "ineligible"
                                    ),
                                "invalid Claude reset marker"
                            );
                            ensure!(
                                matches!(
                                    m.reason.as_str(),
                                    "" | "no_grant"
                                        | "unknown_grant"
                                        | "not_next_grant"
                                        | "grant_id_required"
                                        | "tenure"
                                        | "other_experiment"
                                        | "authorization_rejected"
                                        | "claim_unconfirmed"
                                        | "upstream_unavailable"
                                        | "result_persistence_failed"
                                ),
                                "invalid Claude reset reason"
                            );
                            (m.operation, m.outcome, m.reason, m.at.timestamp_micros())
                        }
                        _ => anyhow::bail!("unrecognized Claude reset fence state"),
                    };
                let saved:bool=sqlx::query_scalar("INSERT INTO claude_reset_org_fences(org_hash,operation,outcome,reason,marked_us,expires_us) VALUES(?1,?2,?3,?4,?5,?6)
                    RETURNING org_hash=?1 AND operation=?2 AND outcome=?3 AND reason=?4 AND marked_us=?5 AND expires_us=?6")
                    .bind(row.key_hash).bind(operation).bind(outcome).bind(reason).bind(marked).bind(row.expires_us).fetch_one(&mut *tx).await?;
                ensure!(saved, "Claude reset fence readback mismatch");
            }
        }
        let saved:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM claude_reset_receipts),(SELECT count(*) FROM claude_reset_org_fences)").fetch_one(&mut *tx).await?;
        ensure!(
            saved == (receipts, count - receipts),
            "Claude reset candidate counts differ"
        );
        sqlx::query("INSERT INTO legacy_claude_reset_manifest(singleton,source_id,receipts,fences) VALUES(1,?,?,?)")
            .bind(source).bind(saved.0).bind(saved.1).execute(&mut *tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
