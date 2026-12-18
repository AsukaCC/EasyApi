use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_account_routes(
        &mut self,
        pg: &mut PgConnection,
    ) -> Result<(i64, i64, i64)> {
        let counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT count(proxy_fallback_origin_id),
            count(*) FILTER (WHERE proxy_fallback_origin_id IS NULL AND proxy_id IS NOT NULL),
            count(*) FILTER (WHERE proxy_fallback_origin_id IS NULL AND proxy_id IS NULL)
            FROM public.accounts WHERE deleted_at IS NULL AND parent_account_id IS NULL",
        )
        .fetch_one(&mut *pg)
        .await?;
        self.write_frame("account-route-counts", &serde_json::to_vec(&counts)?)?;
        let mut rows = sqlx::query_scalar::<_, String>(concat!(
            include_str!("proxy_route_policies.sql"),
            " SELECT json_build_object(
            'account',a.id, 'in_fallback',a.proxy_fallback_origin_id IS NOT NULL,
            'unresolved',(a.proxy_fallback_origin_id IS NOT NULL AND (f.id IS NULL OR f.unresolved))
                OR (a.proxy_id IS NOT NULL AND (p.id IS NULL OR p.unresolved)),
            'current',p.endpoint,'current_policy',p.policy,
            'origin',f.endpoint,'origin_policy',f.policy)::text
            FROM public.accounts a
            LEFT JOIN policies p ON p.id=a.proxy_id
            LEFT JOIN policies f ON f.id=a.proxy_fallback_origin_id
            WHERE a.deleted_at IS NULL AND a.parent_account_id IS NULL
                AND (a.proxy_id IS NOT NULL OR a.proxy_fallback_origin_id IS NOT NULL)
            ORDER BY a.id"
        ))
        .fetch(pg);
        let mut seen = 0;
        while let Some(row) = rows.try_next().await? {
            let raw = Zeroizing::new(row);
            self.write_frame(&format!("account-route:{seen}"), raw.as_bytes())?;
            seen += 1;
        }
        ensure!(
            seen == counts.0 + counts.1,
            "account route source count mismatch"
        );
        Ok(counts)
    }

    pub(super) async fn install_account_routes(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let (fallback, assigned, direct): (i64, i64, i64) =
            serde_json::from_slice(&self.read_frame("account-route-counts")?)?;
        let source = Uuid::parse_str(&self.source)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for i in 0..fallback + assigned {
            let frame = self.read_frame(&format!("account-route:{i}"))?;
            store.archive_account_route(&mut tx, source, &frame).await?;
        }
        let saved: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM legacy_account_fallback_origins),
            (SELECT count(*) FROM legacy_account_kinds WHERE length(assigned_route)>0)",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            (fallback, assigned) == saved,
            "account route candidate count mismatch"
        );
        let marked = sqlx::query("UPDATE legacy_account_kinds AS k SET assigned_route=X''
            WHERE parent_account_id IS NULL AND assigned_route IS NULL
            AND NOT EXISTS (SELECT 1 FROM legacy_account_deletions d WHERE d.account_id=k.account_id)
            AND NOT EXISTS (SELECT 1 FROM legacy_account_fallback_origins f WHERE f.source_account_id=k.account_id)")
            .execute(&mut *tx).await?;
        ensure!(
            marked.rows_affected() == u64::try_from(direct)?,
            "direct route candidate count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
