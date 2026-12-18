//! Read the stopped gateway's Redis and PostgreSQL snapshots. The staging file
//! contains only encrypted frames. The candidate receives keyed task indexes.
use super::{
    archive::open_copy,
    prompt_cache::Cache,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

const PATTERNS: [&str; 3] = [
    "sticky_session:*:openai:grok-video:*",
    "grok_video_pending:*",
    "grok_video_billed:*",
];
#[derive(Default, Serialize)]
pub(super) struct Audit {
    redis_supplied: bool,
    durable_keys: u64,
    #[serde(skip)]
    framed: u64,
    expired_during_scan: u64,
    expired_before_install: u64,
    duplicate_scan_records: u64,
    bindings: u64,
    pending_quotes: u64,
    claims: u64,
    claims_without_durable_charge: u64,
}
#[derive(Serialize, Deserialize)]
struct Entry<T> {
    key: T,
    value: T,
    expires_ms: i64,
}

impl Stage {
    pub(super) async fn collect_video_cache(
        &mut self,
        pg: &mut PgConnection,
        cache: Option<&mut Cache>,
    ) -> Result<()> {
        let mut sources=vec!["SELECT DISTINCT api_key_id::text AS key_id,request_id FROM public.usage_logs WHERE api_key_id IS NOT NULL AND request_id LIKE 'grok-video:%'".to_owned()];
        // Older histories can predate one of the two durable deduplication tables.
        for table in [
            "public.usage_billing_dedup",
            "public.usage_billing_dedup_archive",
        ] {
            let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
                .bind(table)
                .fetch_one(&mut *pg)
                .await?;
            if exists {
                sources.push(format!("SELECT api_key_id::text AS key_id,request_id FROM {table} WHERE request_id LIKE 'grok-video:%'"));
            }
        }
        let union = sources.join(" UNION ");
        let expected: i64 =
            sqlx::query_scalar(&format!("SELECT count(*) FROM ({union}) AS charges"))
                .fetch_one(&mut *pg)
                .await?;
        let mut audit = Audit::default();
        let mut rows = sqlx::query_as::<_, (String, String)>(&union).fetch(&mut *pg);
        while let Some(pair) = rows
            .try_next()
            .await
            .context("cannot read historical video charge identities")?
        {
            self.write_frame(
                &format!("video-charge:{}", audit.durable_keys),
                &Zeroizing::new(serde_json::to_vec(&pair)?),
            )?;
            audit.durable_keys += 1;
        }
        ensure!(
            audit.durable_keys == u64::try_from(expected)?,
            "source video charge count mismatch"
        );
        if let Some(cache) = cache {
            audit.redis_supplied = true;
            let mut absolute = None;
            for pattern in PATTERNS {
                let mut cursor = 0u64;
                loop {
                    let (next, keys) = cache.scan_keys(pattern, cursor).await?;
                    for key in keys {
                        let Some((expires_ms, bytes)) =
                            cache.expiring_string(&key, MAX_ROW, &mut absolute).await?
                        else {
                            audit.expired_during_scan += 1;
                            continue;
                        };
                        let value = std::str::from_utf8(&bytes)
                            .ok()
                            .context("invalid historical video task text")?;
                        let row = Zeroizing::new(serde_json::to_vec(&Entry {
                            key: key.as_str(),
                            value,
                            expires_ms,
                        })?);
                        self.write_document(&format!("video-cache:{}", audit.framed), &row)?;
                        audit.framed += 1;
                    }
                    if next == 0 {
                        break;
                    }
                    cursor = next;
                }
            }
        }
        self.video_cache_audit = Some(audit);
        Ok(())
    }
    pub(super) async fn install_video_cache(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let mut audit = self
            .video_cache_audit
            .take()
            .context("missing historical video inventory")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for n in 0..audit.durable_keys {
            let row = self.read_frame(&format!("video-charge:{n}"))?;
            let (key, stable): (String, String) = serde_json::from_slice(&row)
                .ok()
                .context("invalid staged video charge")?;
            store
                .import_grok_video_debit(&mut tx, &key, &stable)
                .await?;
        }
        for n in 0..audit.framed {
            let row = self.read_document(&format!("video-cache:{n}"))?;
            let entry: Entry<String> = serde_json::from_slice(&row)
                .ok()
                .context("invalid staged video cache entry")?;
            let inserted = store
                .import_grok_video_cache(
                    &mut tx,
                    &self.source,
                    &entry.key,
                    &entry.value,
                    entry.expires_ms,
                )
                .await?;
            if !inserted {
                audit.duplicate_scan_records += 1;
            }
        }
        audit.expired_before_install=sqlx::query("DELETE FROM legacy_grok_video_cache WHERE expires_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER)")
            .execute(&mut *tx).await?.rows_affected();
        let (bindings,pending,claims,unresolved):(i64,i64,i64,i64)=sqlx::query_as(
            "SELECT count(*) FILTER(WHERE kind='binding'),count(*) FILTER(WHERE kind='pending'),count(*) FILTER(WHERE kind='claim'),
             count(*) FILTER(WHERE kind='claim' AND NOT EXISTS(SELECT 1 FROM legacy_grok_video_debits d WHERE d.key_id=c.key_id AND d.charge_tag=c.charge_tag))
             FROM legacy_grok_video_cache c").fetch_one(&mut *tx).await?;
        (
            audit.bindings,
            audit.pending_quotes,
            audit.claims,
            audit.claims_without_durable_charge,
        ) = (
            bindings.try_into()?,
            pending.try_into()?,
            claims.try_into()?,
            unresolved.try_into()?,
        );
        ensure!(
            audit.bindings
                + audit.pending_quotes
                + audit.claims
                + audit.expired_before_install
                + audit.duplicate_scan_records
                == audit.framed,
            "restored video cache count mismatch"
        );
        let durable: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_grok_video_debits")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            u64::try_from(durable)? == audit.durable_keys,
            "restored video charge identity count mismatch"
        );
        tx.commit().await?;
        self.video_cache_audit = Some(audit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_frame_plaintext_can_roundtrip_escaped_task_ids_and_nested_quotes() {
        let key = "grok_video_pending:user:key:task\"";
        let value = r#"{"model":"grok-imagine-video","video_resolution":"720p"}"#;
        let bytes = serde_json::to_vec(&Entry {
            key,
            value,
            expires_ms: 999,
        })
        .unwrap();
        let got: Entry<String> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            (got.key.as_str(), got.value.as_str(), got.expires_ms),
            (key, value, 999)
        );
    }
}
