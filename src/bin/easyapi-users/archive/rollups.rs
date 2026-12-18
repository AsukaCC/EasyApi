use super::Stage;
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, SqliteConnection};

type State = (Option<String>, Option<i64>, Option<String>, i64);
type Bucket = (String, String, String);

impl Stage {
    pub(super) async fn collect_group_rollups(&mut self, pg: &mut PgConnection) -> Result<()> {
        let state: State = sqlx::query_as(
            "SELECT s.closed_before::text,(extract(epoch FROM s.retained_from)*1000000)::bigint,
                    s.timezone_name,c.n FROM (SELECT count(*) n FROM public.usage_group_daily_rollups) c
             LEFT JOIN public.usage_group_rollup_state s ON s.id=1",
        ).fetch_one(&mut *pg).await.context("cannot read group rollup boundary")?;
        self.write_frame("group-rollup-state", &serde_json::to_vec(&state)?)?;
        let mut rows = sqlx::query_as::<_, Bucket>(
            "SELECT bucket_date::text,group_id::text,actual_cost::text FROM public.usage_group_daily_rollups
             ORDER BY bucket_date::text COLLATE \"C\", group_id::text COLLATE \"C\"",
        ).fetch(pg);
        let mut count = 0;
        while let Some(bucket) = rows
            .try_next()
            .await
            .context("cannot read daily group cost")?
        {
            self.write_frame(
                &format!("group-rollup:{count}"),
                &serde_json::to_vec(&bucket)?,
            )?;
            count += 1;
        }
        ensure!(count == state.3, "group rollup count differs from snapshot");
        Ok(())
    }

    pub(super) async fn install_group_rollups(&mut self, db: &mut SqliteConnection) -> Result<()> {
        let (closed, retained, zone, count): State =
            serde_json::from_slice(&self.read_frame("group-rollup-state")?)?;
        let mut expected = Sha256::new();
        for i in 0..count {
            let frame = self.read_frame(&format!("group-rollup:{i}"))?;
            expected.update((frame.len() as u64).to_be_bytes());
            expected.update(&frame[..]);
            let (day, id, cost): Bucket = serde_json::from_slice(&frame)?;
            easyapi::usage_cost_e10(&cost).context("invalid daily group cost")?;
            sqlx::query("INSERT INTO legacy_group_daily_rollups(bucket_date,group_id,actual_cost) VALUES(?,?,?)")
                .bind(day).bind(id).bind(cost).execute(&mut *db).await?;
        }
        sqlx::query("INSERT INTO legacy_group_rollup_state(singleton,source_id,closed_before,retained_us,timezone_name) VALUES(1,?,?,?,?)")
            .bind(&self.source).bind(&closed).bind(retained).bind(&zone).execute(&mut *db).await?;
        let state: State = sqlx::query_as(
            "SELECT closed_before,retained_us,timezone_name,
            (SELECT count(*) FROM legacy_group_daily_rollups)
            FROM legacy_group_rollup_state WHERE singleton=1 AND source_id=?",
        )
        .bind(&self.source)
        .fetch_one(&mut *db)
        .await?;
        ensure!(
            state == (closed, retained, zone, count),
            "group rollup boundary or count differs"
        );

        let mut actual = Sha256::new();
        let mut rows = sqlx::query_as::<_, Bucket>(
            "SELECT bucket_date,group_id,actual_cost FROM legacy_group_daily_rollups ORDER BY bucket_date,group_id",
        ).fetch(db);
        while let Some(row) = rows.try_next().await? {
            let bytes = serde_json::to_vec(&row)?;
            actual.update((bytes.len() as u64).to_be_bytes());
            actual.update(bytes);
        }
        ensure!(
            expected.finalize() == actual.finalize(),
            "group daily cost differs from source"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;
    use std::io::Seek;

    #[tokio::test]
    async fn candidate_compares_each_group_day_before_publishing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("candidate.sqlite");
        let (_store, mut db) = crate::archive::empty_copy_with_store(&path).await?;
        let mut stage = Stage::open(
            &path,
            uuid::Uuid::now_v7(),
            false,
            crate::Mode::RehearseKeys,
        )?;
        stage.write_frame(
            "group-rollup-state",
            &serde_json::to_vec(&("2026-01-03", 0, "UTC", 2))?,
        )?;
        for (i, cost) in ["1.0000000001", "2.0000000002"].iter().enumerate() {
            stage.write_frame(
                &format!("group-rollup:{i}"),
                &serde_json::to_vec(&("2026-01-02", format!("group-{i}"), cost))?,
            )?;
        }
        // Preserve both count and total, but exchange the two groups' costs.
        sqlx::raw_sql(
            "CREATE TRIGGER swap_amounts AFTER INSERT ON legacy_group_rollup_state
            BEGIN UPDATE legacy_group_daily_rollups SET actual_cost=CASE group_id
                WHEN 'group-0' THEN '2.0000000002' ELSE '1.0000000001' END; END;",
        )
        .execute(&mut db)
        .await?;
        stage.spool.rewind()?;
        let mut tx = db.begin().await?;
        let error = stage.install_group_rollups(&mut tx).await.unwrap_err();
        assert!(error.to_string().contains("group daily cost differs"));
        tx.rollback().await?;
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legacy_group_daily_rollups")
                .fetch_one(&mut db)
                .await?,
            0
        );
        sqlx::query("DROP TRIGGER swap_amounts")
            .execute(&mut db)
            .await?;
        stage.spool.rewind()?;
        let mut tx = db.begin().await?;
        stage.install_group_rollups(&mut tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
