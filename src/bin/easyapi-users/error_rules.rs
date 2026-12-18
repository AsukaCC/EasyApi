use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;

const TABLE: &str = "error_passthrough_rules";

#[derive(Deserialize, Serialize)]
struct Rule {
    id: String,
    config: Value,
    created_at: String,
    updated_at: String,
}

impl Stage {
    pub(super) async fn collect_error_rules(
        &mut self,
        pg: &mut PgConnection,
        expected: i64,
    ) -> Result<()> {
        let mut rows=sqlx::query_scalar::<_,Option<String>>(
            "SELECT CASE WHEN octet_length(doc)<=$1 THEN doc END FROM (
               SELECT r.id, jsonb_build_object('id',r.id,'config',to_jsonb(r)-'id'-'created_at'-'updated_at',
                 'created_at',to_char(r.created_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
                 'updated_at',to_char(r.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'))::text doc
               FROM public.error_passthrough_rules r) rules ORDER BY id"
        ).bind(MAX_ROW as i64).fetch(pg);
        self.write_frame(TABLE, &expected.to_be_bytes())?;
        let mut count = 0;
        while let Some(raw) = rows
            .try_next()
            .await
            .context("cannot read legacy error rules")?
        {
            let mut rule: Rule =
                serde_json::from_str(&raw.context("error rule exceeds migration bound")?)
                    .context("invalid legacy error rule row")?;
            uuid::Uuid::parse_str(&rule.id).context("invalid legacy error rule ID")?;
            for t in [&rule.created_at, &rule.updated_at] {
                chrono::DateTime::parse_from_rfc3339(t)
                    .context("invalid legacy error rule timestamp")?;
            }
            rule.config = easyapi::Store::legacy_error_rule_config(rule.config)?;
            self.write_frame(TABLE, &serde_json::to_vec(&rule)?)?;
            count += 1;
        }
        ensure!(count == expected, "legacy error rule inventory mismatch");
        Ok(())
    }

    pub(super) async fn install_error_rules(&mut self, path: &Path) -> Result<()> {
        let expected = i64::from_be_bytes(self.read_frame(TABLE)?.as_slice().try_into()?);
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for _ in 0..expected {
            let rule: Rule = serde_json::from_slice(&self.read_frame(TABLE)?)?;
            sqlx::query("INSERT INTO error_passthrough_rules(id,config,created_at,updated_at) VALUES(?,?,?,?) ON CONFLICT(id) DO NOTHING")
                .bind(&rule.id).bind(rule.config.to_string()).bind(&rule.created_at).bind(&rule.updated_at)
                .execute(&mut *tx).await?;
            let (config, created, updated): (String, String, String) = sqlx::query_as(
                "SELECT config,created_at,updated_at FROM error_passthrough_rules WHERE id=?",
            )
            .bind(&rule.id)
            .fetch_one(&mut *tx)
            .await?;
            ensure!(
                serde_json::from_str::<Value>(&config)? == rule.config
                    && created == rule.created_at
                    && updated == rule.updated_at,
                "candidate error rule conflicts with source"
            );
        }
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM error_passthrough_rules")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(count == expected, "candidate error rule count mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Seek;

    #[tokio::test]
    async fn conflict_rolls_back_batch_and_identical_replay_preserves_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("candidate.sqlite");
        let mut db = super::super::archive::empty_copy(&path).await?;
        let source = uuid::Uuid::now_v7();
        let mut stage = Stage::open(&path, source, false, super::super::Mode::RehearseKeys)?;
        let config = easyapi::Store::legacy_error_rule_config(
            json!({"name":"fixture","enabled":false,"priority":-1,
            "error_codes":[404],"keywords":null,"platforms":null,"match_mode":"any","passthrough_code":true,
            "response_code":null,"passthrough_body":true,"custom_message":null,"skip_monitoring":false,"description":null}),
        )?;
        assert_eq!(config["keywords"], json!([]));
        let ids = [
            uuid::Uuid::now_v7().to_string(),
            uuid::Uuid::now_v7().to_string(),
        ];
        let stamp = "2025-01-01T00:00:00.123456Z";
        stage.write_frame(TABLE, &2i64.to_be_bytes())?;
        for id in &ids {
            stage.write_frame(
                TABLE,
                &serde_json::to_vec(
                    &json!({"id":id,"config":config,"created_at":stamp,"updated_at":stamp}),
                )?,
            )?;
        }
        let mut local = config.clone();
        local["enabled"] = json!(true);
        sqlx::query(
            "INSERT INTO error_passthrough_rules(id,config,created_at,updated_at) VALUES(?,?,?,?)",
        )
        .bind(&ids[1])
        .bind(local.to_string())
        .bind(stamp)
        .bind(stamp)
        .execute(&mut db)
        .await?;
        stage.spool.rewind()?;
        assert!(stage.install_error_rules(&path).await.is_err());
        let remaining: Vec<(String, i64)> =
            sqlx::query_as("SELECT id,enabled FROM error_passthrough_rules")
                .fetch_all(&mut db)
                .await?;
        assert_eq!(remaining, vec![(ids[1].clone(), 1)]);
        sqlx::query("DELETE FROM error_passthrough_rules WHERE id=?")
            .bind(&ids[1])
            .execute(&mut db)
            .await?;
        for _ in 0..2 {
            stage.spool.rewind()?;
            stage.install_error_rules(&path).await?;
            assert_eq!(
                sqlx::query_scalar::<_, i64>(
                    "SELECT count(*) FROM error_passthrough_rules WHERE enabled=0"
                )
                .fetch_one(&mut db)
                .await?,
                2
            );
        }
        Ok(())
    }
}
