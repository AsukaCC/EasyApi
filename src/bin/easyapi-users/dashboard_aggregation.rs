//! Preserve aggregates whose underlying usage logs have already expired in the source.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;

const METRICS: &str = "requests,input_tokens,output_tokens,cache_create,cache_read,duration_ms,base_e10,paid_e10,account_e14,active_users";

#[derive(Clone, Copy)]
enum Projection {
    Hours,
    Days,
    HourUsers,
    DayUsers,
    Watermark,
}
const PARTS: [Projection; 5] = [
    Projection::Hours,
    Projection::Days,
    Projection::HourUsers,
    Projection::DayUsers,
    Projection::Watermark,
];
impl Projection {
    fn name(self) -> &'static str {
        match self {
            Self::Hours => "hour",
            Self::Days => "day",
            Self::HourUsers => "hour-users",
            Self::DayUsers => "day-users",
            Self::Watermark => "watermark",
        }
    }
    fn source(self) -> String {
        let micros = |v: &str| format!("(extract(epoch FROM {v})*1000000)::bigint");
        let day = micros("(bucket_date::timestamp AT TIME ZONE $1)");
        let hour_day = micros("(date_trunc('day',bucket_start AT TIME ZONE $1) AT TIME ZONE $1)");
        let hour = micros("bucket_start");
        let (table, fields) = match self {
            Self::Hours | Self::Days => {
                let (table, bucket, day) = if matches!(self, Self::Hours) {
                    ("usage_dashboard_hourly", hour, hour_day)
                } else {
                    ("usage_dashboard_daily", day.clone(), day)
                };
                let mut fields = vec![bucket, day, "is_admin::int".into()];
                for (all, admin, scale) in [
                    ("total_requests", "admin_requests", 0),
                    ("input_tokens", "admin_input_tokens", 0),
                    ("output_tokens", "admin_output_tokens", 0),
                    ("cache_creation_tokens", "admin_cache_creation_tokens", 0),
                    ("cache_read_tokens", "admin_cache_read_tokens", 0),
                    ("total_duration_ms", "admin_total_duration_ms", 0),
                    ("total_cost", "admin_total_cost", 10),
                    ("actual_cost", "admin_actual_cost", 10),
                    ("account_cost", "admin_account_cost", 14),
                    ("active_users", "admin_active_users", 0),
                ] {
                    let expr = format!("(CASE WHEN is_admin THEN {admin} ELSE {all}-{admin} END)");
                    fields.push(if scale == 0 {
                        expr
                    } else {
                        format!("({expr}*{})::numeric(38,0)::text", 10_i64.pow(scale))
                    });
                }
                return format!(
                    "SELECT json_build_array({})::text FROM public.{table} CROSS JOIN (VALUES(false),(true)) roles(is_admin)",
                    fields.join(",")
                );
            }
            Self::HourUsers => (
                "usage_dashboard_hourly_users",
                format!("{hour},{hour_day},user_id::text"),
            ),
            Self::DayUsers => (
                "usage_dashboard_daily_users",
                format!("{day},user_id::text"),
            ),
            Self::Watermark => (
                "usage_dashboard_aggregation_watermark",
                micros("last_aggregated_at"),
            ),
        };
        format!("SELECT json_build_array({fields})::text FROM public.{table}")
    }
    fn insert(self) -> String {
        let (table, cols) = match self {
            Self::Hours | Self::Days => (
                "dashboard_rollups",
                format!("bucket_us,day_us,admin,{METRICS}"),
            ),
            Self::HourUsers => ("dashboard_hour_users", "bucket_us,day_us,user_id".into()),
            Self::DayUsers => ("dashboard_day_users", "day_us,user_id".into()),
            Self::Watermark => ("dashboard_watermarks", "end_us".into()),
        };
        let (extra, value) = if matches!(self, Self::Hours | Self::Days) {
            (
                ",period",
                if matches!(self, Self::Hours) {
                    ",'hour'"
                } else {
                    ",'day'"
                },
            )
        } else {
            ("", "")
        };
        let fields = (0..cols.split(',').count())
            .map(|i| format!("json_extract(?2,'$[{i}]')"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "INSERT INTO {table}(scope{extra},{cols}) VALUES(?1{value},{fields}) RETURNING json_array({cols})"
        )
    }
}

impl Stage {
    pub(super) async fn collect_dashboard_aggregation(
        &mut self,
        pg: &mut PgConnection,
    ) -> Result<i64> {
        let zone = easyapi::deployment_timezone()?;
        self.write_frame("dashboard-aggregate-zone", zone.name().as_bytes())?;
        let mut total = 0;
        for part in PARTS {
            let sql = part.source();
            let count_sql = format!("SELECT count(*) FROM ({sql}) projection");
            let mut count_query = sqlx::query_scalar::<_, i64>(&count_sql);
            if !matches!(part, Projection::Watermark) {
                count_query = count_query.bind(zone.name());
            }
            let expected = count_query
                .fetch_one(&mut *pg)
                .await
                .context("cannot count dashboard aggregation snapshot")?;
            self.write_frame(
                &format!("dashboard-{}-count", part.name()),
                &expected.to_be_bytes(),
            )?;
            let mut query = sqlx::query_scalar::<_, String>(&sql);
            if !matches!(part, Projection::Watermark) {
                query = query.bind(zone.name());
            }
            let mut rows = query.fetch(&mut *pg);
            let mut count = 0_i64;
            while let Some(row) = rows
                .try_next()
                .await
                .context("cannot read dashboard aggregation snapshot")?
            {
                if matches!(part, Projection::Hours | Projection::Days) {
                    let values: Vec<Value> = serde_json::from_str(&row)?;
                    ensure!(
                        values.len() == 13
                            && values[3..8]
                                .iter()
                                .chain(&values[12..13])
                                .all(|v| v.as_u64().is_some())
                            && values[9..12].iter().all(|v| v
                                .as_str()
                                .and_then(|s| s.parse::<i128>().ok())
                                .is_some_and(|n| n >= 0)),
                        "inconsistent source dashboard totals"
                    );
                }
                self.write_frame(
                    &format!("dashboard-{}:{count}", part.name()),
                    row.as_bytes(),
                )?;
                count += 1;
            }
            ensure!(
                count == expected,
                "dashboard rollup count changed inside snapshot"
            );
            total += count;
        }
        Ok(total)
    }

    pub(super) async fn install_dashboard_aggregation(&mut self, path: &Path) -> Result<()> {
        let zone = self.read_frame("dashboard-aggregate-zone")?;
        let zone = std::str::from_utf8(&zone)?.parse::<Tz>()?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String =
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(source == self.source, "dashboard aggregate source mismatch");
        let scope = format!("{zone}/archive/{source}");
        for part in PARTS {
            let count = i64::from_be_bytes(
                self.read_frame(&format!("dashboard-{}-count", part.name()))?
                    .as_slice()
                    .try_into()?,
            );
            let sql = part.insert();
            for i in 0..count {
                let frame = self.read_frame(&format!("dashboard-{}:{i}", part.name()))?;
                let text = std::str::from_utf8(&frame)?;
                let saved: String = sqlx::query_scalar(&sql)
                    .bind(&scope)
                    .bind(text)
                    .fetch_one(&mut *tx)
                    .await
                    .context("cannot install dashboard aggregation row")?;
                ensure!(
                    serde_json::from_str::<Value>(&saved)? == serde_json::from_str::<Value>(text)?,
                    "dashboard aggregation readback mismatch"
                );
            }
        }
        tx.commit().await?;
        Ok(())
    }
}
