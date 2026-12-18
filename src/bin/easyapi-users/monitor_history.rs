use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, path::Path};

type Column = (&'static str, &'static str, &'static str, bool);
const fn col(name: &'static str, ty: &'static str) -> Column {
    (name, name, ty, false)
}
const fn timestamp(name: &'static str, target: &'static str, nullable: bool) -> Column {
    (name, target, "timestamptz", nullable)
}

#[derive(Clone, Copy)]
enum Facts {
    Metrics,
    Users,
    Errors,
    Latency,
    Watermark,
}
impl Facts {
    fn target(self) -> &'static str {
        match self {
            Self::Metrics => "monitor_metrics",
            Self::Users => "monitor_user_metrics",
            Self::Errors => "monitor_error_metrics",
            Self::Latency => "monitor_latency_histograms",
            Self::Watermark => "monitor_watermarks",
        }
    }
    fn columns(self, rollup: bool) -> Vec<Column> {
        if matches!(self, Self::Watermark) {
            return vec![
                col("id", "int2"),
                timestamp("usage_coverage_start", "usage_coverage_start_us", true),
                timestamp("error_coverage_start", "error_coverage_start_us", true),
                timestamp("data_through", "data_through_us", true),
                timestamp("last_successful_at", "last_successful_us", true),
                timestamp("backfill_cursor", "backfill_cursor_us", true),
                timestamp("updated_at", "updated_us", false),
            ];
        }
        let mut columns = vec![
            timestamp("bucket_start", "bucket_us", false),
            col("platform", "text"),
            col("group_id", "uuid"),
            col("model", "text"),
        ];
        if rollup {
            columns.push(col("bucket_seconds", "int4"));
        }
        if matches!(self, Self::Users | Self::Latency) {
            columns.push(col("user_id", "uuid"));
        }
        match self {
            Self::Metrics | Self::Users => {
                if matches!(self, Self::Metrics) {
                    columns.extend([
                        col("upstream_affected_requests", "int8"),
                        col("upstream_attempt_count", "int8"),
                    ]);
                }
                columns.extend(
                    [
                        "success_requests",
                        "error_requests",
                        "input_tokens",
                        "output_tokens",
                        "cache_creation_tokens",
                        "cache_read_tokens",
                        "ttft_sum_ms",
                        "ttft_count",
                        "duration_sum_ms",
                        "duration_count",
                    ]
                    .map(|n| col(n, "int8")),
                );
                columns.push(timestamp("computed_at", "computed_us", false));
            }
            Self::Errors => columns.extend([
                col("error_category", "text"),
                col("taxonomy_version", "int2"),
                col("error_requests", "int8"),
            ]),
            Self::Latency => columns.extend([
                col("metric", "text"),
                col("upper_bound_ms", "int4"),
                col("sample_count", "int8"),
            ]),
            Self::Watermark => unreachable!(),
        }
        columns
    }
    fn order(self, rollup: bool) -> String {
        if matches!(self, Self::Watermark) {
            return "id".into();
        }
        let prefix = if rollup { "bucket_seconds," } else { "" };
        let extra = match self {
            Self::Users => ",user_id",
            Self::Errors => ",error_category,taxonomy_version",
            Self::Latency => ",user_id,metric,upper_bound_ms",
            _ => "",
        };
        format!("{prefix}bucket_start,platform,group_id,model{extra}")
    }
}
const TABLES: [(&str, Facts, bool); 9] = [
    ("channel_monitor_v2_metrics_1m", Facts::Metrics, false),
    ("channel_monitor_v2_metrics_rollup", Facts::Metrics, true),
    ("channel_monitor_v2_user_metrics_1m", Facts::Users, false),
    ("channel_monitor_v2_user_metrics_rollup", Facts::Users, true),
    ("channel_monitor_v2_error_metrics_1m", Facts::Errors, false),
    (
        "channel_monitor_v2_error_metrics_rollup",
        Facts::Errors,
        true,
    ),
    (
        "channel_monitor_v2_latency_histograms_1m",
        Facts::Latency,
        false,
    ),
    (
        "channel_monitor_v2_latency_histograms_rollup",
        Facts::Latency,
        true,
    ),
    ("channel_monitor_v2_watermarks", Facts::Watermark, false),
];
pub(super) fn counts(totals: &BTreeMap<String, i64>) -> BTreeMap<&'static str, i64> {
    TABLES
        .iter()
        .map(|&(name, _, _)| (name, totals[name]))
        .collect()
}
fn table<'a>(name: &'static str, columns: &'a [Column]) -> ReceiptTable<'a> {
    ReceiptTable {
        name,
        frame: name,
        columns,
        schema_error: "unexpected channel monitor history schema",
    }
}
impl Stage {
    pub(super) async fn collect_monitor_history(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
    ) -> Result<()> {
        for (name, kind, rollup) in TABLES {
            let columns = kind.columns(rollup);
            let descriptor = table(name, &columns);
            descriptor.check(pg).await?;
            let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM public.{name}"))
                .fetch_one(&mut *pg)
                .await?;
            totals.insert(name.into(), count);
            self.write_frame(name, &count.to_be_bytes())?;
            let query = format!(
                "SELECT json_build_array({})::text FROM public.{name} ORDER BY {}",
                descriptor.source_projection(),
                kind.order(rollup)
            );
            let mut rows = sqlx::query_scalar::<_, String>(&query).fetch(&mut *pg);
            let mut n = 0;
            while let Some(row) = rows
                .try_next()
                .await
                .with_context(|| format!("cannot read {name}"))?
            {
                self.write_document(&format!("{name}:{n}"), row.as_bytes())?;
                n += 1;
            }
            ensure!(n == count, "source count mismatch for {name}");
        }
        Ok(())
    }
    pub(super) async fn install_monitor_history(&mut self, path: &Path) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for (name, kind, rollup) in TABLES {
            let columns = kind.columns(rollup);
            let target = kind.target();
            let insert = table(name, &columns).insert_sql(target);
            let count = i64::from_be_bytes(self.read_frame(name)?.as_slice().try_into()?);
            for n in 0..count {
                let bytes = self.read_document(&format!("{name}:{n}"))?;
                let raw = std::str::from_utf8(&bytes)?;
                let saved: String = sqlx::query_scalar(&insert)
                    .bind(raw)
                    .fetch_one(&mut *tx)
                    .await
                    .with_context(|| format!("cannot install {name}"))?;
                ensure!(
                    serde_json::from_str::<Value>(&saved)? == serde_json::from_str::<Value>(raw)?,
                    "monitor fact readback mismatch for {name}"
                );
            }
            let scope = match (kind, rollup) {
                (Facts::Watermark, _) => "",
                (_, true) => " WHERE bucket_seconds<>60",
                (_, false) => " WHERE bucket_seconds=60",
            };
            let actual: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {target}{scope}"))
                .fetch_one(&mut *tx)
                .await?;
            ensure!(actual == count, "candidate count mismatch for {name}");
        }
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
