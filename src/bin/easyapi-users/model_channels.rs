//! Project the upstream channel graph into the same documents the Rust service reads.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::value::RawValue;
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::{collections::BTreeMap, path::Path};
use zeroize::Zeroizing;

pub(super) const TABLES: [&str; 7] = [
    "channels",
    "channel_groups",
    "channel_model_pricing",
    "channel_pricing_intervals",
    "channel_account_stats_pricing_rules",
    "channel_account_stats_model_pricing",
    "channel_account_stats_pricing_intervals",
];

#[derive(Deserialize)]
struct Channel<'a> {
    id: String,
    name: String,
    description: String,
    status: String,
    created_us: i64,
    updated_us: i64,
    group_ids: Vec<String>,
    #[serde(borrow)]
    config: &'a RawValue,
}

impl Channel<'_> {
    async fn install(self, db: &mut SqliteConnection) -> Result<()> {
        let config = self.config.get();
        ensure!(
            easyapi::Store::can_read_legacy_channel(config),
            "unreadable channel configuration"
        );
        sqlx::query("INSERT INTO model_channels(id,name,description,status,created_us,updated_us,config) VALUES(?,?,?,?,?,?,?)")
            .bind(&self.id).bind(&self.name).bind(&self.description).bind(&self.status)
            .bind(self.created_us).bind(self.updated_us).bind(config)
            .execute(&mut *db).await.context("cannot insert candidate channel")?;
        let equal: bool = sqlx::query_scalar("SELECT name=? AND description=? AND status=? AND created_us=? AND updated_us=? AND config=? FROM model_channels WHERE id=?")
            .bind(&self.name).bind(&self.description).bind(&self.status).bind(self.created_us)
            .bind(self.updated_us).bind(config).bind(&self.id).fetch_one(&mut *db).await?;
        ensure!(equal, "candidate channel readback mismatch");
        for group in &self.group_ids {
            sqlx::query("INSERT INTO model_channel_groups(channel_id,group_id) VALUES(?,?)")
                .bind(&self.id)
                .bind(group)
                .execute(&mut *db)
                .await
                .context("cannot bind candidate channel group")?;
        }
        let groups: Vec<String> = sqlx::query_scalar(
            "SELECT group_id FROM model_channel_groups WHERE channel_id=? ORDER BY group_id",
        )
        .bind(&self.id)
        .fetch_all(db)
        .await?;
        ensure!(
            groups == self.group_ids,
            "candidate channel binding mismatch"
        );
        Ok(())
    }
}

impl Stage {
    pub(super) async fn collect_model_channels(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
    ) -> Result<()> {
        let mut counts = [0i64; 7];
        for (i, table) in TABLES.iter().enumerate() {
            counts[i] = sqlx::query_scalar(&format!("SELECT count(*) FROM public.{table}"))
                .fetch_one(&mut *pg)
                .await?;
            totals.insert((*table).into(), counts[i]);
        }
        self.write_frame("model-channel-counts", &serde_json::to_vec(&counts)?)?;
        let mut rows =
            sqlx::query_scalar::<_, String>(include_str!("model_channels.sql")).fetch(pg);
        let mut n = 0;
        while let Some(raw) = rows
            .try_next()
            .await
            .context("cannot project source channels")?
        {
            let raw = Zeroizing::new(raw);
            self.write_document(&format!("model-channel:{n}"), raw.as_bytes())?;
            n += 1;
        }
        ensure!(n == counts[0], "source channel count mismatch");
        Ok(())
    }

    pub(super) async fn install_model_channels(&mut self, path: &Path) -> Result<()> {
        let counts: [i64; 7] = serde_json::from_slice(&self.read_frame("model-channel-counts")?)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for n in 0..counts[0] {
            let raw = self.read_document(&format!("model-channel:{n}"))?;
            let channel: Channel = serde_json::from_slice(&raw)
                .map_err(|_| anyhow::anyhow!("invalid source channel fields"))?;
            channel.install(&mut tx).await?;
        }
        let actual:(i64,i64,i64,i64,i64,i64,i64)=sqlx::query_as(
            "WITH prices AS (SELECT p.value FROM model_channels c,json_each(c.config,'$.model_pricing') p),
             rules AS (SELECT r.value FROM model_channels c,json_each(c.config,'$.account_stats_pricing_rules') r),
             stats AS (SELECT p.value FROM rules r,json_each(r.value,'$.pricing') p)
             SELECT (SELECT count(*) FROM model_channels),(SELECT count(*) FROM model_channel_groups),
             (SELECT count(*) FROM prices),(SELECT count(*) FROM prices p,json_each(p.value,'$.intervals')),
             (SELECT count(*) FROM rules),(SELECT count(*) FROM stats),
             (SELECT count(*) FROM stats p,json_each(p.value,'$.intervals'))"
        ).fetch_one(&mut *tx).await?;
        ensure!(
            counts
                == [
                    actual.0, actual.1, actual.2, actual.3, actual.4, actual.5, actual.6
                ],
            "candidate channel inventory mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
