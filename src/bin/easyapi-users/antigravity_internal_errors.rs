//! Capture only counters belonging to live Antigravity accounts in the paired snapshot.
use super::{archive::open_copy, prompt_cache::Cache, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;

#[derive(Default, Serialize)]
pub(super) struct Audit {
    redis_supplied: bool,
    source_accounts: u64,
    counters: u64,
}

#[derive(Serialize, Deserialize)]
struct Record {
    account: Uuid,
    rounds: i64,
    expires_ms: i64,
}

impl Stage {
    pub(super) async fn collect_internal_errors(
        &mut self,
        pg: &mut PgConnection,
        cache: Option<&mut Cache>,
    ) -> Result<()> {
        let mut audit = Audit::default();
        if let Some(cache) = cache {
            audit.redis_supplied = true;
            let mut absolute_expiry = None;
            let mut accounts = sqlx::query_scalar::<_, String>(
                "SELECT id::text FROM public.accounts WHERE deleted_at IS NULL AND platform='antigravity' AND type='oauth' ORDER BY id"
            ).fetch(pg);
            while let Some(account) = accounts.try_next().await? {
                let account = Uuid::parse_str(&account)?;
                audit.source_accounts += 1;
                let key = format!("internal500_count:account:{account}");
                let Some((expires_ms, raw)) = cache
                    .expiring_string(&key, 19, &mut absolute_expiry)
                    .await?
                else {
                    continue;
                };
                let rounds = std::str::from_utf8(&raw)
                    .ok()
                    .and_then(|s| s.parse::<i64>().ok())
                    .filter(|n| *n > 0)
                    .context("invalid Antigravity error count")?;
                self.write_frame(
                    &format!("antigravity-internal:{}", audit.counters),
                    &serde_json::to_vec(&Record {
                        account,
                        rounds,
                        expires_ms,
                    })?,
                )?;
                audit.counters += 1;
            }
        }
        self.antigravity_internal_errors = Some(audit);
        Ok(())
    }

    pub(super) async fn install_internal_errors(&mut self, path: &Path) -> Result<()> {
        let count = self
            .antigravity_internal_errors
            .as_ref()
            .context("missing Antigravity error inventory")?
            .counters;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String = sqlx::query_scalar(
            "SELECT source_id FROM legacy_account_creation_manifest WHERE singleton=1",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            source == self.source,
            "Antigravity error snapshot source mismatch"
        );
        for i in 0..count {
            let row: Record =
                serde_json::from_slice(&self.read_frame(&format!("antigravity-internal:{i}"))?)?;
            sqlx::query("INSERT INTO legacy_antigravity_internal_errors(account_id,rounds,expires_ms) VALUES(?,?,?)")
                .bind(row.account.to_string()).bind(row.rounds).bind(row.expires_ms).execute(&mut *tx).await?;
        }
        let stored: i64 =
            sqlx::query_scalar("SELECT count(*) FROM legacy_antigravity_internal_errors")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            u64::try_from(stored)? == count,
            "candidate Antigravity error counts differ"
        );
        tx.commit().await?;
        Ok(())
    }
}
