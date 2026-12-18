use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_linked_shadows(&mut self, pg: &mut PgConnection) -> Result<i64> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.accounts WHERE parent_account_id IS NOT NULL AND deleted_at IS NULL")
            .fetch_one(&mut *pg).await?;
        self.write_frame("linked-shadow-count", &count.to_be_bytes())?;
        // Only the three child-owned model settings are selected from credentials.
        // The parent's OAuth material remains in the separately authorized account export.
        let mut rows = sqlx::query_scalar::<_,Option<String>>(concat!(include_str!("proxy_route_policies.sql"), "SELECT CASE WHEN octet_length(doc)<=$1 THEN doc END FROM
            (SELECT s.id,json_build_object('child',s.id,'parent',s.parent_account_id,
            'dimension',s.quota_dimension,'name',s.name,'notes',s.notes,'concurrency',s.concurrency,
            'priority',s.priority,'rate',s.rate_multiplier,'auto_pause',s.auto_pause_on_expired,
            'expires',floor(extract(epoch FROM s.expires_at))::bigint,
            'updated_us',(extract(epoch FROM s.updated_at)*1000000)::bigint,'extra',s.extra,
            'models',coalesce((SELECT jsonb_object_agg(key,value) FROM jsonb_each(s.credentials)
                WHERE key IN ('model_mapping','compact_model_mapping','model_reasoning_efforts')),'{}'::jsonb),
            'unresolved',(s.proxy_id IS NOT NULL AND (p.id IS NULL OR p.unresolved))
                OR (s.proxy_fallback_origin_id IS NOT NULL AND (f.id IS NULL OR f.unresolved)),
            'proxy',p.endpoint,'proxy_policy',p.policy,'fallback',f.endpoint,'fallback_policy',f.policy)::text doc
            FROM public.accounts s LEFT JOIN policies p ON p.id=s.proxy_id
            LEFT JOIN policies f ON f.id=s.proxy_fallback_origin_id
            WHERE s.parent_account_id IS NOT NULL AND s.deleted_at IS NULL) q ORDER BY id"))
            .bind(8_i32 << 20).fetch(pg);
        let mut n = 0;
        while let Some(row) = rows.try_next().await? {
            let raw =
                Zeroizing::new(row.context("linked account metadata exceeds migration bound")?);
            self.write_document(&format!("linked-shadow:{n}"), raw.as_bytes())?;
            n += 1;
        }
        ensure!(n == count, "linked account source count changed");
        Ok(count)
    }
    pub(super) async fn install_linked_shadows(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("linked-shadow-count")?
                .as_slice()
                .try_into()?,
        );
        let source = Uuid::parse_str(&self.source)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for index in 0..count {
            let raw = self.read_document(&format!("linked-shadow:{index}"))?;
            store.archive_linked_shadow(&mut tx, source, &raw).await?;
        }
        let inserted=sqlx::query("INSERT INTO legacy_spark_shadow_manifest SELECT 1,?,? WHERE
            (SELECT count(*) FROM legacy_spark_shadows)=? AND
            (SELECT count(*) FROM legacy_account_kinds k WHERE parent_account_id IS NOT NULL AND NOT EXISTS
             (SELECT 1 FROM legacy_account_deletions d WHERE d.account_id=k.account_id))=?")
            .bind(&self.source).bind(count).bind(count).bind(count).execute(&mut *tx).await?;
        ensure!(
            inserted.rows_affected() == 1,
            "linked account candidate count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
