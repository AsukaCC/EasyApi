//! Classify inside the source snapshot. Raw diagnostics and request IDs are
//! never written to the spool or destination.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, path::Path};

const CATEGORY: &str = include_str!("../../channel_monitor/aggregate/error_category.sql");
const TABLE: &str = "monitor_imported_errors";
const ELIGIBLE: &str = "NOT is_count_tokens AND (status_code>=400 OR error_type='cyber_policy')";

// The Go detail classifier matches literal substrings. The rollup taxonomy SQL
// uses LIKE patterns, where an underscore also matches a single character.
fn detail_classifier() -> String {
    let needles = regex::Regex::new(r"diagnostic LIKE '%([^%]+)%'").unwrap();
    needles
        .replace_all(CATEGORY, "strpos(diagnostic,'${1}') > 0")
        .into_owned()
}

impl Stage {
    pub(super) async fn collect_monitor_errors(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
    ) -> Result<()> {
        let count: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM public.ops_error_logs WHERE {ELIGIBLE}"
        ))
        .fetch_one(&mut *pg)
        .await?;
        self.write_frame(TABLE, &count.to_be_bytes())?;
        totals.insert(TABLE.into(), count);
        let query = include_str!("monitor_errors.sql")
            .replace("{category}", CATEGORY)
            .replace("{detail_category}", &detail_classifier());
        let mut rows = sqlx::query_as::<_, (String, String, Vec<u8>)>(&query)
            .bind(easyapi::MONITOR_PRIVATE_SAMPLE)
            .fetch(pg);
        let mut n = 0;
        while let Some((raw, key, identity)) = rows
            .try_next()
            .await
            .context("cannot project historical monitor errors")?
        {
            let key = zeroize::Zeroizing::new(key);
            let mut fields: Vec<Value> = serde_json::from_str(&raw)?;
            let message = fields
                .get_mut(13)
                .context("missing projected monitor sample")?;
            *message = json!(easyapi::monitor_sample(
                message
                    .as_str()
                    .context("invalid projected monitor sample")?
            ));
            fields.push(json!(hex::encode(
                self.tag(b"monitor-sample-group", &identity)
            )));
            fields.push(json!(hex::encode(
                self.tag(b"monitor-error-request\0", key.as_bytes())
            )));
            self.write_document(&format!("{TABLE}:{n}"), &serde_json::to_vec(&fields)?)?;
            n += 1;
        }
        ensure!(n == count, "monitor error source count mismatch");
        totals.insert("monitor_error_samples".into(), n);
        Ok(())
    }
    pub(super) async fn install_monitor_errors(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(self.read_frame(TABLE)?.as_slice().try_into()?);
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let fields = "id,created_us,user_id,group_id,platform,model,category,upstream_affected,upstream_attempts,sample_category,sample_kind,sample_status,sample_upstream,sample_message,sample_has_request,sample_tag,request_tag";
        let params = (0..fields.split(',').count())
            .map(|n| format!("json_extract(?1,'$[{n}]')"))
            .collect::<Vec<_>>()
            .join(",");
        let query = format!(
            "INSERT INTO {TABLE}({fields}) VALUES({params}) RETURNING json_array({fields})"
        );
        for n in 0..count {
            let bytes = self.read_document(&format!("{TABLE}:{n}"))?;
            let raw = std::str::from_utf8(&bytes)?;
            let saved: String = sqlx::query_scalar(&query)
                .bind(raw)
                .fetch_one(&mut *tx)
                .await?;
            ensure!(
                serde_json::from_str::<Value>(&saved)? == serde_json::from_str::<Value>(raw)?,
                "historical monitor error mismatch"
            );
        }
        let (actual,samples):(i64,i64) = sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE sample_category IS NOT NULL AND sample_kind IS NOT NULL AND sample_status IS NOT NULL AND sample_upstream IS NOT NULL AND sample_message IS NOT NULL AND sample_tag IS NOT NULL AND sample_has_request IS NOT NULL) FROM monitor_imported_errors")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            actual == count && samples == count,
            "monitor error candidate sample count mismatch"
        );
        sqlx::query("INSERT INTO monitor_error_manifest VALUES(1,?,?)")
            .bind(&self.source)
            .bind(count)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
