//! Fixed-layout PG receipt tables: bounded encrypted frames and per-row SQLite readback.
use super::stage::{MAX_ROW, Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{PgConnection, SqliteConnection};
use zeroize::Zeroizing;

pub(super) struct ReceiptTable<'a> {
    pub name: &'static str,
    pub frame: &'static str,
    pub columns: &'a [(&'static str, &'static str, &'static str, bool)],
    pub schema_error: &'static str,
}
impl ReceiptTable<'_> {
    pub async fn check(&self, pg: &mut PgConnection) -> Result<()> {
        let count = self.check_required_columns(pg).await?;
        ensure!(count == self.columns.len(), self.schema_error);
        Ok(())
    }
    pub async fn check_required_columns(&self, pg: &mut PgConnection) -> Result<usize> {
        let shape:Vec<(String,String,bool)>=sqlx::query_as("SELECT column_name::text,udt_name::text,is_nullable='YES' FROM information_schema.columns WHERE table_schema='public' AND table_name=$1").bind(self.name).fetch_all(pg).await?;
        ensure!(
            self.columns.iter().all(|&(n, _, ty, b)| shape
                .iter()
                .any(|(col, t, nullable)| col == n && t == ty && *nullable == b)),
            self.schema_error
        );
        Ok(shape.len())
    }
    pub fn source_projection(&self) -> String {
        self.columns
            .iter()
            .map(|&(name, _, ty, _)| match ty {
                "timestamptz" => format!("(extract(epoch FROM {name})*1000000)::bigint"),
                "bool" => format!("{name}::integer"),
                "uuid" | "jsonb" | "numeric" => format!("{name}::text"),
                "date" => format!("to_char({name},'YYYY-MM-DD')"),
                _ => name.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(",")
    }
    pub async fn collect(
        &self,
        pg: &mut PgConnection,
        stage: &mut Stage,
        count: i64,
    ) -> Result<()> {
        self.collect_ordered(pg, stage, count, "id").await
    }
    pub async fn collect_ordered(
        &self,
        pg: &mut PgConnection,
        stage: &mut Stage,
        count: i64,
        order: &'static str,
    ) -> Result<()> {
        let projection = self.source_projection();
        let query = format!(
            "SELECT CASE WHEN octet_length(doc)<={MAX_ROW} THEN doc END FROM (SELECT {order},json_build_array({projection})::text doc FROM public.{}) r ORDER BY {order}",
            self.name
        );
        let mut rows = sqlx::query_scalar::<_, Option<String>>(&query).fetch(pg);
        let mut n = 0;
        while let Some(row) = rows
            .try_next()
            .await
            .context("cannot read subscription ledger")?
        {
            let row =
                Zeroizing::new(row.context("subscription ledger row exceeds migration bound")?);
            stage.write_frame(&format!("{}:{n}", self.frame), row.as_bytes())?;
            n += 1;
        }
        ensure!(n == count, "subscription ledger source count mismatch");
        Ok(())
    }
    pub fn insert_sql(&self, target: &str) -> String {
        let fields = self
            .columns
            .iter()
            .map(|c| c.1)
            .collect::<Vec<_>>()
            .join(",");
        let values = (0..self.columns.len())
            .map(|i| format!("json_extract(?1,'$[{i}]')"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "INSERT INTO {}({fields}) VALUES({values}) RETURNING json_array({fields})",
            target
        )
    }
    pub async fn install(
        &self,
        db: &mut SqliteConnection,
        stage: &mut Stage,
        count: i64,
    ) -> Result<()> {
        self.install_into(db, stage, count, self.name).await
    }
    pub async fn install_into(
        &self,
        db: &mut SqliteConnection,
        stage: &mut Stage,
        count: i64,
        target: &'static str,
    ) -> Result<()> {
        let query = self.insert_sql(target);
        for i in 0..count {
            let frame = stage.read_frame(&format!("{}:{i}", self.frame))?;
            let raw = std::str::from_utf8(&frame).context("invalid subscription ledger frame")?;
            let saved: String = sqlx::query_scalar(&query)
                .bind(raw)
                .fetch_one(&mut *db)
                .await
                .context("cannot install subscription ledger row")?;
            ensure!(
                serde_json::from_str::<Value>(&saved)? == serde_json::from_str::<Value>(raw)?,
                "subscription ledger readback mismatch"
            );
        }
        Ok(())
    }
}
