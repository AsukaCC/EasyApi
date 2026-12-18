//! Dashboard totals come from daily rows, while RPM and TPM always read the latest receipts.
use super::{
    DAY, HOUR, day_start, instant,
    rollup::{Saved, Totals},
    scope,
};
use crate::{
    gemini_config::Aggregation,
    groups::point_number,
    usage_history::{Error, Result, admin::stats::Measures, filters::midnight},
};
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(in crate::usage_history::admin) struct UsageView {
    pub zone: Tz,
    pub archive: bool,
    pub role: &'static str,
    pub now: DateTime<Utc>,
    pub config: Aggregation,
    pub snapshot: bool,
}
#[derive(Default)]
struct Summary {
    lifetime: Totals,
    today: Totals,
    hourly_active: i64,
}

impl UsageView {
    pub async fn fill(&self, db: &mut SqliteConnection, result: &mut Value) -> Result<()> {
        let now = self.now.timestamp_micros();
        let scope = scope(db, self.archive, self.zone).await?;
        let today = midnight(self.now.with_timezone(&self.zone).date_naive(), self.zone);
        let hour = now.div_euclid(HOUR) * HOUR;
        let summary = if self.config.enabled || self.role != "regular" {
            self.aggregated(db, &scope, today, hour).await?
        } else {
            self.from_receipts(db, today, hour).await?
        };
        for (prefix, t) in [("total", &summary.lifetime), ("today", &summary.today)] {
            let [input, output, create, read] = t.tokens;
            let tokens = t
                .tokens
                .into_iter()
                .try_fold(0i64, i64::checked_add)
                .ok_or(Error::Storage)?;
            for (field, value) in [
                ("requests", t.requests),
                ("input_tokens", input),
                ("output_tokens", output),
                ("cache_creation_tokens", create),
                ("cache_read_tokens", read),
                ("tokens", tokens),
            ] {
                result[format!("{prefix}_{field}")] = json!(value);
            }
            result[format!("{prefix}_cost")] = json!(point_number(t.base, 10));
            result[format!("{prefix}_actual_cost")] = json!(point_number(t.paid, 10));
            if self.snapshot {
                result[format!("{prefix}_account_cost")] = json!(point_number(t.account, 14));
            }
        }
        result["average_duration_ms"] =
            json!(summary.lifetime.duration as f64 / summary.lifetime.requests.max(1) as f64);
        result["active_users"] = json!(summary.today.active);
        result["hourly_active_users"] = json!(summary.hourly_active);
        let sql = "SELECT count(*),coalesce(sum(input_tokens+output_tokens),0) FROM personal_usage_history m WHERE measured_us>=?1 AND archived<=?3 AND
            (?2='all' OR EXISTS(SELECT 1 FROM users u WHERE u.id=m.user_id AND (u.role='admin')=(?2='admin')))";
        let (requests, tokens): (i64, i64) = sqlx::query_as(sql)
            .bind(now - 300_000_000)
            .bind(self.role)
            .bind(self.archive)
            .fetch_one(&mut *db)
            .await?;
        result["rpm"] = json!(requests / 5);
        result["tpm"] = json!(tokens / 5);
        if self.role == "regular" {
            let end: i64 =
                sqlx::query_scalar("SELECT end_us FROM dashboard_watermarks WHERE scope=?")
                    .bind(scope)
                    .fetch_optional(db)
                    .await?
                    .unwrap_or(0);
            result["stats_updated_at"] =
                json!(instant(end)?.to_rfc3339_opts(SecondsFormat::Secs, true));
            let delay = self
                .config
                .interval_seconds
                .saturating_add(self.config.lookback_seconds)
                .saturating_mul(1_000_000);
            result["stats_stale"] =
                json!(!self.config.enabled || end <= 0 || now.saturating_sub(end) > delay);
        } else {
            result["stats_updated_at"] = json!("");
            result["stats_stale"] = json!(false);
        }
        Ok(())
    }

    async fn aggregated(
        &self,
        db: &mut SqliteConnection,
        scope: &str,
        today: i64,
        hour: i64,
    ) -> Result<Summary> {
        let mut summary = Summary::default();
        let role = match self.role {
            "all" => None,
            r => Some(r == "admin"),
        };
        let mut rows=sqlx::query_as::<_,Saved>("SELECT * FROM dashboard_rollups WHERE scope=?1 AND period='day' AND (?2 IS NULL OR admin=?2)")
            .bind(scope).bind(role).fetch(&mut *db);
        while let Some(row) = rows.try_next().await? {
            let totals = row.totals()?;
            summary.lifetime.add(&totals)?;
            if row.bucket_us == today {
                summary.today.add(&totals)?;
            }
        }
        drop(rows);
        summary.hourly_active=sqlx::query_scalar("SELECT coalesce(sum(active_users),0) FROM dashboard_rollups WHERE scope=?1 AND period='hour' AND bucket_us=?2 AND (?3 IS NULL OR admin=?3)")
            .bind(scope).bind(hour).bind(role).fetch_one(db).await?;
        Ok(summary)
    }

    async fn from_receipts(
        &self,
        db: &mut SqliteConnection,
        today: i64,
        hour: i64,
    ) -> Result<Summary> {
        #[derive(sqlx::FromRow)]
        struct Entry {
            archived: bool,
            #[sqlx(flatten)]
            measures: Measures,
            measured_us: i64,
            user_id: String,
            duration_ms: Option<i64>,
        }
        let now = self.now.timestamp_micros();
        let start = day_start(
            now.saturating_sub(
                self.config
                    .retention
                    .usage_logs_days
                    .max(1)
                    .saturating_mul(DAY),
            ),
        );
        let sql = "SELECT m.archived,m.measured_us,m.user_id,m.duration_ms,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,
            m.base_cost,m.actual_cost,m.account_base,m.rate FROM usage_report_rows m JOIN users u ON u.id=m.user_id
            WHERE u.role<>'admin' AND m.archived<=? AND m.measured_us>=? AND m.measured_us<?";
        let mut rows = sqlx::query_as::<_, Entry>(sql)
            .bind(self.archive)
            .bind(start.min(today).min(hour))
            .bind((today + DAY).max(hour + HOUR))
            .fetch(db);
        let mut summary = Summary::default();
        let (mut daily, mut hourly) = (HashSet::new(), HashSet::new());
        while let Some(row) = rows.try_next().await? {
            let (base, paid) = row.measures.usage_costs(row.archived)?;
            let t = Totals {
                requests: 1,
                tokens: row.measures.tokens(),
                duration: row.duration_ms.unwrap_or(0),
                base,
                paid,
                account: row.measures.account_cost(base, row.archived)?,
                active: 0,
            };
            if (start..now).contains(&row.measured_us) {
                summary.lifetime.add(&t)?;
            }
            if (today..today + DAY).contains(&row.measured_us) {
                summary.today.add(&t)?;
                daily.insert(row.user_id.clone());
            }
            if (hour..hour + HOUR).contains(&row.measured_us) {
                hourly.insert(row.user_id);
            }
        }
        summary.today.active = daily.len() as i64;
        summary.hourly_active = hourly.len() as i64;
        Ok(summary)
    }
}
