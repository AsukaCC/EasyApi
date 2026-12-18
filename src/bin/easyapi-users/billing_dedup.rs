//! Stream both PostgreSQL billing catalogs in one snapshot, including keys whose usage has expired.
mod live;
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, sqlx::FromRow)]
struct Entry {
    key_id: String,
    request_id: String,
    live_id: Option<String>,
    live_fp: Option<String>,
    cold_fp: Option<String>,
    live_us: Option<i64>,
    cold_us: Option<i64>,
    archived_us: Option<i64>,
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct Counts {
    live_usage: live::Coverage,
    identities: i64,
    live: Option<i64>,
    cold: Option<i64>,
}

async fn count(pg: &mut PgConnection, table: &'static str) -> Result<Option<i64>> {
    if sqlx::query_scalar::<_, bool>("SELECT to_regclass($1) IS NOT NULL")
        .bind(table)
        .fetch_one(&mut *pg)
        .await?
    {
        Ok(Some(
            sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(pg)
                .await?,
        ))
    } else {
        Ok(None)
    }
}

impl Stage {
    pub(super) async fn collect_billing_keys(&mut self, pg: &mut PgConnection) -> Result<i64> {
        let live = count(pg, "public.usage_billing_dedup").await?;
        let cold = count(pg, "public.usage_billing_dedup_archive").await?;
        let hot_sql = if live.is_some() {
            "SELECT api_key_id::text key_id,request_id,id::text live_id,request_fingerprint live_fp,
             (extract(epoch FROM created_at)*1000000)::bigint live_us FROM public.usage_billing_dedup"
        } else {
            "SELECT NULL::text key_id,NULL::text request_id,NULL::text live_id,NULL::text live_fp,NULL::bigint live_us WHERE false"
        };
        let cold_sql = if cold.is_some() {
            "SELECT api_key_id::text key_id,request_id,request_fingerprint cold_fp,
             (extract(epoch FROM created_at)*1000000)::bigint cold_us,(extract(epoch FROM archived_at)*1000000)::bigint archived_us
             FROM public.usage_billing_dedup_archive"
        } else {
            "SELECT NULL::text key_id,NULL::text request_id,NULL::text cold_fp,NULL::bigint cold_us,NULL::bigint archived_us WHERE false"
        };
        let query=format!("WITH h AS ({hot_sql}), c AS ({cold_sql}) SELECT key_id,request_id,live_id,live_fp,cold_fp,live_us,cold_us,archived_us
            FROM h FULL JOIN c USING(key_id,request_id) ORDER BY key_id,request_id");
        let mut rows = sqlx::query_as::<_, Entry>(&query).fetch(&mut *pg);
        let (mut identities, mut hot_seen, mut cold_seen) = (0, 0, 0);
        while let Some(e) = rows
            .try_next()
            .await
            .context("cannot read source billing identities")?
        {
            ensure!(
                e.live_fp
                    .as_ref()
                    .zip(e.cold_fp.as_ref())
                    .is_none_or(|(a, b)| a.trim() == b.trim()),
                "conflicting historical billing fingerprints"
            );
            ensure!(
                e.live_fp.is_some() == e.live_us.is_some()
                    && e.live_id.is_some() == e.live_us.is_some()
                    && e.cold_fp.is_some() == e.cold_us.is_some()
                    && e.archived_us.is_some() == e.cold_us.is_some(),
                "incomplete source billing identity"
            );
            hot_seen += i64::from(e.live_us.is_some());
            cold_seen += i64::from(e.cold_us.is_some());
            self.write_frame(
                &format!("billing-key:{identities}"),
                &Zeroizing::new(serde_json::to_vec(&e)?),
            )?;
            identities += 1;
        }
        ensure!(
            hot_seen == live.unwrap_or(0) && cold_seen == cold.unwrap_or(0),
            "source billing key count mismatch"
        );
        drop(rows);
        let live_usage = live::source(pg, live.is_some(), cold.is_some()).await?;
        self.billing_dedup = Some(Counts {
            live_usage,
            identities,
            live,
            cold,
        });
        Ok(identities)
    }

    pub(super) async fn install_billing_keys(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let expected = self.billing_dedup.context("missing billing key snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(source == self.source, "billing key source mismatch");
        for n in 0..expected.identities {
            let e: Entry = serde_json::from_slice(&self.read_frame(&format!("billing-key:{n}"))?)
                .ok()
                .context("invalid staged billing identity")?;
            let tag = store.billing_request_tag(&e.request_id);
            let fp = store.legacy_billing_fingerprint(
                e.live_fp
                    .as_deref()
                    .or(e.cold_fp.as_deref())
                    .context("missing billing fingerprint")?,
            );
            sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,source_row_id,live_us,archive_created_us,archived_us)
                        VALUES(?,?,?,?,?,?,?,?)")
                .bind(&e.key_id).bind(&tag).bind(&fp).bind(&source).bind(&e.live_id).bind(e.live_us).bind(e.cold_us).bind(e.archived_us)
                .execute(&mut *tx).await.context("cannot restore billing identity")?;
            let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM usage_billing_keys WHERE key_id=? AND request_tag=? AND fingerprint=? AND source=?
                        AND source_row_id IS ? AND live_us IS ? AND archive_created_us IS ? AND archived_us IS ?)")
                .bind(e.key_id).bind(tag).bind(fp).bind(&source).bind(e.live_id).bind(e.live_us).bind(e.cold_us).bind(e.archived_us)
                .fetch_one(&mut *tx).await?;
            ensure!(same, "billing key readback mismatch");
        }
        let totals:(i64,i64,i64)=sqlx::query_as("SELECT count(*),count(live_us),count(archive_created_us) FROM usage_billing_keys WHERE source=?")
            .bind(&source).fetch_one(&mut *tx).await?;
        ensure!(
            totals
                == (
                    expected.identities,
                    expected.live.unwrap_or(0),
                    expected.cold.unwrap_or(0)
                ),
            "billing key candidate count mismatch"
        );
        ensure!(
            live::installed(&mut tx, store, &source).await? == expected.live_usage,
            "historical Live usage and billing key associations differ"
        );
        sqlx::query("INSERT INTO legacy_usage_billing_manifest VALUES(1,?,?,?,?)")
            .bind(source)
            .bind(expected.identities)
            .bind(expected.live)
            .bind(expected.cold)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
