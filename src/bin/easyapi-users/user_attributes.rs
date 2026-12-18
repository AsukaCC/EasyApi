//! Copy attribute definitions, user values and MCP authorizations with exact field readback.
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

// PostgreSQL JSONB fields travel as text so SQL NULL and JSON null remain distinct.
const TABLES: [(&str, &str, &str); 6] = [
    (
        "user_attribute_definitions",
        "id,key,name,type,description,options,required,validation,placeholder,display_order,enabled,created_us,updated_us,deleted_us",
        "id::text,key,name,type,description,options::text,required::int,validation::text,placeholder,display_order,enabled::int,(extract(epoch FROM created_at)*1000000)::bigint,(extract(epoch FROM updated_at)*1000000)::bigint,(extract(epoch FROM deleted_at)*1000000)::bigint",
    ),
    (
        "user_attribute_values",
        "id,user_id,attribute_id,value,created_us,updated_us",
        "id::text,user_id::text,attribute_id::text,value,(extract(epoch FROM created_at)*1000000)::bigint,(extract(epoch FROM updated_at)*1000000)::bigint",
    ),
    (
        "mcp_oauth_grants",
        "id,client_id,client_name,user_id,token_version,resource,scope,read_only,created_at_us,expires_at_us,last_used_at_us,revoked_at_us",
        "id,client_id,client_name,user_id::text,token_version,resource,scope,read_only::int,(extract(epoch FROM created_at)*1000000)::bigint,(extract(epoch FROM expires_at)*1000000)::bigint,(extract(epoch FROM last_used_at)*1000000)::bigint,(extract(epoch FROM revoked_at)*1000000)::bigint",
    ),
    (
        "user_avatars",
        "source_id,user_id,storage_provider,storage_key,url,content_type,byte_size,sha256,created_at,updated_at",
        "id::text,user_id::text,storage_provider,storage_key,url,content_type,byte_size,sha256,to_char(created_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),to_char(updated_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')",
    ),
    (
        "announcements",
        "id,title,content,status,notify_mode,targeting,starts_at_us,ends_at_us,created_by,updated_by,created_at_us,updated_at_us",
        "id::text,title,content,status,notify_mode,targeting::text,(extract(epoch FROM starts_at)*1000000)::bigint,(extract(epoch FROM ends_at)*1000000)::bigint,created_by::text,updated_by::text,(extract(epoch FROM created_at)*1000000)::bigint,(extract(epoch FROM updated_at)*1000000)::bigint",
    ),
    (
        "announcement_reads",
        "source_id,user_id,announcement_id,read_at_us,source_created_at_us",
        "id::text,user_id::text,announcement_id::text,(extract(epoch FROM read_at)*1000000)::bigint,(extract(epoch FROM created_at)*1000000)::bigint",
    ),
];

impl Stage {
    pub(super) async fn collect_directory_records(
        &mut self,
        pg: &mut PgConnection,
        expected: [i64; 6],
    ) -> Result<()> {
        let shape: bool = sqlx::query_scalar("SELECT count(*) FILTER (WHERE table_name='user_attribute_definitions')=14 AND count(*) FILTER (WHERE table_name='user_attribute_values')=6 FROM information_schema.columns WHERE table_schema='public' AND ((table_name='user_attribute_definitions' AND ((column_name='id' AND data_type='uuid') OR (column_name IN ('key','name','type','placeholder') AND data_type='character varying') OR (column_name='description' AND data_type='text') OR (column_name IN ('options','validation') AND data_type='jsonb') OR (column_name IN ('required','enabled') AND data_type='boolean') OR (column_name='display_order' AND data_type='integer') OR (column_name IN ('created_at','updated_at','deleted_at') AND data_type='timestamp with time zone'))) OR (table_name='user_attribute_values' AND ((column_name IN ('id','user_id','attribute_id') AND data_type='uuid') OR (column_name='value' AND data_type='text') OR (column_name IN ('created_at','updated_at') AND data_type='timestamp with time zone'))))").fetch_one(&mut *pg).await?;
        ensure!(shape, "unsupported user attribute schema");
        let shape:bool=sqlx::query_scalar("SELECT count(*)=12 FROM information_schema.columns WHERE table_schema='public' AND table_name='mcp_oauth_grants' AND ((column_name IN ('id','client_name','scope') AND data_type='character varying') OR (column_name IN ('client_id','resource') AND data_type='text') OR (column_name='user_id' AND data_type='uuid') OR (column_name='read_only' AND data_type='boolean') OR (column_name='token_version' AND data_type='bigint') OR (column_name IN ('created_at','expires_at','last_used_at','revoked_at') AND data_type='timestamp with time zone'))").fetch_one(&mut *pg).await?;
        ensure!(shape, "unsupported MCP authorization schema");
        for ((table, _, fields), count) in TABLES.into_iter().zip(expected) {
            let query = format!(
                "SELECT CASE WHEN octet_length(doc)<={MAX_ROW} THEN doc END FROM (SELECT id,json_build_array({fields})::text doc FROM public.{table}) r ORDER BY id"
            );
            let mut rows = sqlx::query_scalar::<_, Option<String>>(&query).fetch(&mut *pg);
            let mut n = 0;
            while let Some(raw) = rows
                .try_next()
                .await
                .context("cannot read user attribute snapshot")?
            {
                let raw = Zeroizing::new(
                    raw.with_context(|| format!("{table} row exceeds migration bound"))?,
                );
                self.write_frame(&format!("{table}:{n}"), raw.as_bytes())?;
                n += 1;
            }
            ensure!(n == count, "user attribute source count mismatch");
        }
        self.directory_counts = Some(expected);
        let frontend: String = sqlx::query_scalar(
            "SELECT coalesce((SELECT CASE WHEN octet_length(value)<=$1 THEN value END FROM public.settings WHERE key='frontend_url'), '') WHERE NOT EXISTS (SELECT 1 FROM public.settings WHERE key='frontend_url' AND octet_length(value)>$1)",
        ).bind(MAX_ROW as i32).fetch_one(&mut *pg).await.context("cannot read bounded frontend URL")?;
        self.write_frame("frontend_url", &serde_json::to_vec(&frontend)?)?;
        Ok(())
    }

    pub(super) async fn install_directory_records(&mut self, path: &Path) -> Result<()> {
        let counts = self
            .directory_counts
            .take()
            .context("missing user attribute snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let certified: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_usage_manifest h JOIN legacy_group_override_manifest g USING(singleton,source_id) WHERE h.source_id=?)").bind(&self.source).fetch_one(&mut *tx).await?;
        ensure!(certified, "user attribute snapshot source mismatch");
        for ((table, fields, _), count) in TABLES.into_iter().zip(counts) {
            let projections = fields
                .split(',')
                .enumerate()
                .map(|(i, _)| format!("json_extract(?1,'$[{i}]')"))
                .collect::<Vec<_>>()
                .join(",");
            let insert = format!(
                "INSERT INTO {table}({fields}) VALUES({projections}) RETURNING json_array({fields})"
            );
            for i in 0..count {
                let raw = self.read_frame(&format!("{table}:{i}"))?;
                let raw = std::str::from_utf8(&raw).context("invalid attribute frame encoding")?;
                let actual: String = sqlx::query_scalar(&insert)
                    .bind(raw)
                    .fetch_one(&mut *tx)
                    .await
                    .context("cannot install user attribute row")?;
                ensure!(
                    serde_json::from_str::<Value>(&actual)? == serde_json::from_str::<Value>(raw)?,
                    "user attribute readback mismatch"
                );
            }
            let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&mut *tx)
                .await?;
            ensure!(n == count, "user attribute candidate count mismatch");
        }
        let frontend: String = serde_json::from_slice(&self.read_frame("frontend_url")?)?;
        let actual: String = sqlx::query_scalar("UPDATE panel_settings SET frontend_url=? WHERE singleton=1 AND (frontend_url='' OR frontend_url=?) RETURNING frontend_url")
            .bind(&frontend).bind(&frontend).fetch_one(&mut *tx).await.context("cannot reconcile frontend URL")?;
        ensure!(actual == frontend, "frontend URL readback mismatch");
        sqlx::query("INSERT INTO legacy_attribute_manifest VALUES(1,?,?,?)")
            .bind(&self.source)
            .bind(counts[0])
            .bind(counts[1])
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
