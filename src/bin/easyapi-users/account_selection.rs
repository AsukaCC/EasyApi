//! Carry the idle-order timestamp across a paired cutover. A request lease
//! belongs to its serving process; count fresh source requests without reading their IDs.
use super::{archive::open_copy, prompt_cache::Cache, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;

#[derive(Default, Serialize)]
pub(super) struct Audit {
    redis_supplied: bool,
    sampled_at: Option<i64>,
    accounts_checked: u64,
    selected_accounts: u64,
    fresh_request_leases: u64,
}

#[derive(Serialize, Deserialize)]
struct Record {
    source_account: String,
    selected_at: i64,
    expires_ms: i64,
}

impl Stage {
    pub(super) async fn collect_openai_selections(
        &mut self,
        pg: &mut PgConnection,
        cache: Option<&mut Cache>,
    ) -> Result<()> {
        let mut audit = Audit::default();
        if let Some(cache) = cache {
            audit.redis_supplied = true;
            let (now, _): (i64, i64) = redis::cmd("TIME")
                .query_async(&mut cache.0)
                .await
                .ok()
                .context("cannot read scheduling snapshot time")?;
            audit.sampled_at = Some(now);
            let mut absolute_expiry = None;
            let mut ids = sqlx::query_scalar::<_, String>(
                "SELECT id::text FROM public.accounts WHERE deleted_at IS NULL
                 AND platform='openai' AND type IN ('apikey','oauth') ORDER BY id",
            )
            .fetch(pg);
            while let Some(id) = ids.try_next().await? {
                audit.accounts_checked += 1;
                let active: u64 = redis::cmd("ZCOUNT")
                    .arg(format!("scheduling:key_leases:{id}"))
                    .arg(format!("({}", now.saturating_sub(90)))
                    .arg("+inf")
                    .query_async(&mut cache.0)
                    .await
                    .ok()
                    .context("cannot count active scheduling leases")?;
                audit.fresh_request_leases += active;
                let key = format!("scheduling:last_selected:{id}");
                if let Some((expires_ms, raw)) = cache
                    .expiring_string(&key, 19, &mut absolute_expiry)
                    .await?
                {
                    let selected_at = std::str::from_utf8(&raw)
                        .ok()
                        .and_then(|s| s.parse::<i64>().ok())
                        .filter(|n| *n > 0 && *n <= expires_ms / 1000)
                        .context("invalid last selection timestamp in cache")?;
                    let record = Record {
                        source_account: id,
                        selected_at,
                        expires_ms,
                    };
                    self.write_frame(
                        &format!("openai-selection:{}", audit.selected_accounts),
                        &serde_json::to_vec(&record)?,
                    )?;
                    audit.selected_accounts += 1;
                }
            }
        }
        self.openai_selections = Some(audit);
        Ok(())
    }

    pub(super) async fn install_openai_selections(&mut self, path: &Path) -> Result<()> {
        let count = self
            .openai_selections
            .as_ref()
            .context("missing account selection inventory")?
            .selected_accounts;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for i in 0..count {
            let r: Record =
                serde_json::from_slice(&self.read_frame(&format!("openai-selection:{i}"))?)?;
            let saved = sqlx::query("INSERT INTO legacy_openai_last_scheduled(account_id,selected_at,expires_ms)
                SELECT k.account_id,?2,?3 FROM legacy_account_kinds k JOIN legacy_account_creation_manifest m ON m.source_id=?4
                WHERE k.account_id=?1 AND k.platform='openai' AND k.account_type IN ('apikey','oauth')
                AND NOT EXISTS(SELECT 1 FROM legacy_account_deletions d WHERE d.account_id=k.account_id)")
                .bind(&r.source_account).bind(r.selected_at).bind(r.expires_ms).bind(&self.source)
                .execute(&mut *tx).await?;
            ensure!(
                saved.rows_affected() == 1,
                "account selection source mismatch"
            );
        }
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_openai_last_scheduled")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            u64::try_from(stored)? == count,
            "account selection inventory mismatch"
        );
        tx.commit().await?;
        Ok(())
    }
}
