use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

// Each source code is independently bound to the same client and resource as its parent.
// Check that invariant before projecting the two duplicate columns through the grant.
const ROWS: [(&str, &str, &str); 2] = [
    (
        "mcp_oauth_codes",
        "code_hash,grant_id,redirect_uri,code_challenge,expires_at_us,consumed_at_us",
        "code_hash,grant_id,redirect_uri,code_challenge,(extract(epoch FROM expires_at)*1000000)::bigint,(extract(epoch FROM consumed_at)*1000000)::bigint",
    ),
    (
        "mcp_oauth_credentials",
        "key_hash,grant_id,kind,expires_at_us,used_at_us",
        "key_hash,grant_id,kind,(extract(epoch FROM expires_at)*1000000)::bigint,(extract(epoch FROM used_at)*1000000)::bigint",
    ),
];

impl Stage {
    pub(super) async fn collect_mcp_credentials(
        &mut self,
        pg: &mut PgConnection,
    ) -> Result<Vec<(&'static str, i64)>> {
        let raw:Option<Option<String>>=sqlx::query_scalar("SELECT CASE WHEN octet_length(value)<=$1 THEN value END FROM public.security_secrets WHERE key='mcp_oauth_client_id_key'")
            .bind(MAX_ROW as i32).fetch_optional(&mut *pg).await.context("cannot read MCP client signing key")?;
        let key = raw
            .map(|v| v.context("MCP signing key exceeds migration bound"))
            .transpose()?
            .map(Zeroizing::new);
        let frame = key.as_ref().map_or(&b"\0"[..], |v| v.trim().as_bytes());
        ensure!(
            key.is_none() || frame.len() >= 32,
            "invalid source MCP signing key length"
        );
        self.write_frame("mcp/client-key", frame)?;
        let conflicts:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.mcp_oauth_codes c LEFT JOIN public.mcp_oauth_grants g ON g.id=c.grant_id WHERE g.id IS NULL OR c.client_id<>g.client_id OR c.resource<>g.resource)").fetch_one(&mut *pg).await?;
        ensure!(
            !conflicts,
            "source MCP authorization code binding conflicts with grant"
        );
        let mut counts = Vec::new();
        for (table, columns, fields) in ROWS {
            let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM public.{table}"))
                .fetch_one(&mut *pg)
                .await?;
            let order = columns.split(',').next().unwrap();
            self.write_frame(&format!("{table}/count"), &count.to_be_bytes())?;
            let sql = format!(
                "SELECT CASE WHEN octet_length(doc)<={MAX_ROW} THEN doc END FROM (SELECT {order},json_build_array({fields})::text doc FROM public.{table}) source ORDER BY {order}"
            );
            let mut rows = sqlx::query_scalar::<_, Option<String>>(&sql).fetch(&mut *pg);
            let mut seen = 0;
            while let Some(row) = rows
                .try_next()
                .await
                .context("cannot read MCP credential snapshot")?
            {
                let row = Zeroizing::new(row.context("MCP credential exceeds migration bound")?);
                self.write_frame(&format!("{table}/{seen}"), row.as_bytes())?;
                seen += 1;
            }
            ensure!(seen == count, "MCP source count changed");
            counts.push((table, count));
        }
        Ok(counts)
    }
    pub(super) async fn install_mcp_credentials(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let same: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_usage_manifest WHERE source_id=?)",
        )
        .bind(&self.source)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(same, "MCP candidate source mismatch");
        let key = self.read_frame("mcp/client-key")?;
        store
            .import_mcp_client_key(&mut tx, (key.as_slice() != b"\0").then_some(key.as_slice()))
            .await?;
        for (table, columns, _) in ROWS {
            let count = i64::from_be_bytes(
                self.read_frame(&format!("{table}/count"))?
                    .as_slice()
                    .try_into()
                    .context("invalid MCP count frame")?,
            );
            ensure!(count >= 0, "invalid MCP row count");
            let values = (0..columns.split(',').count())
                .map(|i| format!("json_extract(?1,'$[{i}]')"))
                .collect::<Vec<_>>()
                .join(",");
            let insert = format!(
                "INSERT INTO {table}({columns}) VALUES({values}) RETURNING json_array({columns})"
            );
            for i in 0..count {
                let row = self.read_frame(&format!("{table}/{i}"))?;
                let row = std::str::from_utf8(&row).context("invalid MCP record")?;
                let saved: String = sqlx::query_scalar(&insert)
                    .bind(row)
                    .fetch_one(&mut *tx)
                    .await
                    .context("cannot project MCP credential")?;
                ensure!(
                    serde_json::from_str::<serde_json::Value>(&saved)?
                        == serde_json::from_str::<serde_json::Value>(row)?,
                    "MCP credential readback mismatch"
                );
            }
            let actual: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&mut *tx)
                .await?;
            ensure!(actual == count, "MCP candidate count mismatch");
        }
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
