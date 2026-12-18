mod detail;
mod ingress;
mod moderation;
mod probe_quota;
mod probes;
mod request_errors;
mod resolution;
mod rollups;
mod system_logs;
mod system_metrics;
use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, ensure};
use futures_util::TryStreamExt;
use request_errors::RequestError;
use rollups::Rollup;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::{Connection, FromRow, PgConnection, SqliteConnection, postgres::PgRow};
use std::{collections::BTreeMap, path::Path};
use system_metrics::SystemMetrics;

trait History:
    Serialize + DeserializeOwned + for<'r> FromRow<'r, PgRow> + Unpin + Send + Sync + PartialEq
{
    const TABLE: &str;
    const SOURCE_COUNT: Option<&str> = None;
    const SOURCE: &str;
    fn sanitize(&mut self, _stage: &Stage) -> Result<()> {
        Ok(())
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self>;
}
#[derive(Serialize, Deserialize, PartialEq, FromRow)]
struct Event {
    id: String,
    rule_id: Option<String>,
    severity: String,
    status: String,
    title: Option<String>,
    description: Option<String>,
    metric_value: Option<f64>,
    threshold_value: Option<f64>,
    dimensions: Option<String>,
    fired_us: i64,
    resolved_us: Option<i64>,
    email_sent: bool,
    created_us: i64,
}
impl History for Event {
    const TABLE: &str = "ops_alert_events";
    const SOURCE:&str="SELECT id::text,rule_id::text,severity,status,title,description,metric_value,threshold_value,dimensions::text,
        (extract(epoch from fired_at)*1000000)::bigint AS fired_us,(extract(epoch from resolved_at)*1000000)::bigint AS resolved_us,
        email_sent,(extract(epoch from created_at)*1000000)::bigint AS created_us FROM public.ops_alert_events ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        ensure!(
            self.metric_value
                .into_iter()
                .chain(self.threshold_value)
                .all(f64::is_finite),
            "unsupported historical event metric"
        );
        Ok(sqlx::query_as("INSERT INTO ops_alert_events(id,rule_id,severity,status,title,description,metric_value,threshold_value,dimensions,fired_us,resolved_us,email_sent,created_us)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *").bind(&self.id).bind(&self.rule_id).bind(&self.severity).bind(&self.status)
            .bind(&self.title).bind(&self.description).bind(self.metric_value).bind(self.threshold_value).bind(&self.dimensions)
            .bind(self.fired_us).bind(self.resolved_us).bind(self.email_sent).bind(self.created_us).fetch_one(db).await?)
    }
}
#[derive(Serialize, Deserialize, PartialEq, FromRow)]
struct Silence {
    id: String,
    rule_id: String,
    platform: String,
    group_id: Option<String>,
    region: Option<String>,
    until_us: i64,
    reason: Option<String>,
    created_by: Option<String>,
    created_us: i64,
}
impl History for Silence {
    const TABLE: &str = "ops_alert_silences";
    const SOURCE:&str="SELECT id::text,rule_id::text,platform,group_id::text,region,
        (extract(epoch from until)*1000000)::bigint AS until_us,reason,created_by::text,
        (extract(epoch from created_at)*1000000)::bigint AS created_us FROM public.ops_alert_silences ORDER BY id";
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_alert_silences(id,rule_id,platform,group_id,region,until_us,reason,created_by,created_us)
            VALUES(?,?,?,?,?,?,?,?,?) RETURNING *").bind(&self.id).bind(&self.rule_id).bind(&self.platform).bind(&self.group_id)
            .bind(&self.region).bind(self.until_us).bind(&self.reason).bind(&self.created_by).bind(self.created_us).fetch_one(db).await?)
    }
}
#[derive(Serialize, Deserialize, PartialEq, FromRow)]
struct Heartbeat {
    job_name: String,
    last_run_us: Option<i64>,
    last_success_us: Option<i64>,
    last_error_us: Option<i64>,
    last_error: Option<String>,
    last_duration_ms: Option<i64>,
    last_result: Option<String>,
    updated_us: i64,
}
impl History for Heartbeat {
    const TABLE: &str = "ops_job_heartbeats";
    const SOURCE: &str = "SELECT job_name,
        (extract(epoch FROM last_run_at)*1000000)::bigint last_run_us,
        (extract(epoch FROM last_success_at)*1000000)::bigint last_success_us,
        (extract(epoch FROM last_error_at)*1000000)::bigint last_error_us,
        left(last_error,600) last_error,last_duration_ms,left(last_result,2048) last_result,
        (extract(epoch FROM updated_at)*1000000)::bigint updated_us
        FROM public.ops_job_heartbeats ORDER BY job_name";
    fn sanitize(&mut self, _stage: &Stage) -> Result<()> {
        use std::sync::LazyLock;
        static EVALUATOR: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(
            r"^rules=[0-9]+ enabled=[0-9]+ evaluated=[0-9]+ created=[0-9]+ resolved=[0-9]+ emails_sent=[0-9]+$"
        ).unwrap()
        });
        // Aggregation workers emit UTC seconds only. Never whitelist free-form suffixes.
        static WINDOW: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"^window=[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\.\.[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$").unwrap()
        });
        static CLEANUP: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"^error_logs=[0-9]+ ingress_rejects=[0-9]+ alert_events=[0-9]+ system_logs=[0-9]+ log_audits=[0-9]+ system_metrics=[0-9]+ hourly_preagg=[0-9]+ daily_preagg=[0-9]+$").unwrap()
        });
        let aggregation = matches!(
            self.job_name.as_str(),
            "ops_preaggregation_hourly" | "ops_preaggregation_daily"
        );
        self.last_error = self.last_error.as_deref().map(easyapi::monitor_sample);
        if let Some(result) = self.last_result.as_mut()
            && !EVALUATOR.is_match(result)
            && !(self.job_name == "ops_cleanup" && CLEANUP.is_match(result))
            && !(aggregation && WINDOW.is_match(result))
        {
            *result = easyapi::monitor_sample(result);
        }
        Ok(())
    }
    async fn install(&self, db: &mut SqliteConnection) -> Result<Self> {
        Ok(sqlx::query_as("INSERT INTO ops_job_heartbeats(job_name,last_run_us,last_success_us,last_error_us,last_error,last_duration_ms,last_result,updated_us)
            VALUES(?,?,?,?,?,?,?,?) RETURNING *").bind(&self.job_name).bind(self.last_run_us).bind(self.last_success_us).bind(self.last_error_us)
            .bind(&self.last_error).bind(self.last_duration_ms).bind(&self.last_result).bind(self.updated_us).fetch_one(db).await?)
    }
}
async fn collect<T: History>(
    stage: &mut Stage,
    pg: &mut PgConnection,
    totals: &mut BTreeMap<String, i64>,
) -> Result<()> {
    let table = T::TABLE;
    let default_count = format!("SELECT count(*) FROM public.{table}");
    let count: i64 = sqlx::query_scalar(T::SOURCE_COUNT.unwrap_or(&default_count))
        .fetch_one(&mut *pg)
        .await?;
    stage.write_frame(table, &count.to_be_bytes())?;
    let mut rows = sqlx::query_as::<_, T>(T::SOURCE).fetch(pg);
    let mut n = 0;
    while let Some(mut row) = rows.try_next().await? {
        row.sanitize(stage)?;
        let bytes = zeroize::Zeroizing::new(serde_cbor_2::to_vec(&row)?);
        stage.write_document(&format!("{table}:{n}"), &bytes)?;
        n += 1;
    }
    ensure!(n == count, "source count mismatch for {table}");
    totals.insert(table.into(), count);
    Ok(())
}
async fn install<T: History>(stage: &mut Stage, db: &mut SqliteConnection) -> Result<()> {
    let table = T::TABLE;
    let count = i64::from_be_bytes(stage.read_frame(table)?.as_slice().try_into()?);
    for n in 0..count {
        let bytes = stage.read_document(&format!("{table}:{n}"))?;
        let source: T = serde_cbor_2::from_slice(&bytes)?;
        ensure!(
            source == source.install(db).await?,
            "historical row mismatch for {table}"
        );
    }
    let actual: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
        .fetch_one(db)
        .await?;
    ensure!(actual == count, "candidate count mismatch for {table}");
    Ok(())
}
impl Stage {
    pub(super) async fn collect_ops_alert_history(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
    ) -> Result<()> {
        collect::<probes::UnownedCount>(self, pg, totals).await?;
        collect::<probes::Probe>(self, pg, totals).await?;
        collect::<probes::Daily>(self, pg, totals).await?;
        collect::<probes::Watermark>(self, pg, totals).await?;
        collect::<Event>(self, pg, totals).await?;
        // The pinned runner executes all of 037, including its final DROP.
        // Some installations have since recreated this table. A present but
        // unreadable relation must still fail migration, never look empty.
        let has_silences: bool = sqlx::query_scalar(
            "SELECT pg_catalog.to_regclass('public.ops_alert_silences') IS NOT NULL",
        )
        .fetch_one(&mut *pg)
        .await?;
        if has_silences {
            collect::<Silence>(self, pg, totals).await?;
        } else {
            self.write_frame(Silence::TABLE, &0_i64.to_be_bytes())?;
            totals.insert(Silence::TABLE.into(), 0);
        }
        totals.insert(
            "ops_alert_silences_table_present".into(),
            i64::from(has_silences),
        );
        collect::<Heartbeat>(self, pg, totals).await?;
        collect::<SystemMetrics>(self, pg, totals).await?;
        collect::<Rollup<false>>(self, pg, totals).await?;
        collect::<Rollup<true>>(self, pg, totals).await?;
        collect::<system_logs::Log>(self, pg, totals).await?;
        collect::<system_logs::CleanupAudit>(self, pg, totals).await?;
        collect::<ingress::Ingress>(self, pg, totals).await?;
        collect::<RequestError>(self, pg, totals).await?;
        collect::<detail::Detail>(self, pg, totals).await?;
        collect::<resolution::Resolution>(self, pg, totals).await?;
        collect::<moderation::Log>(self, pg, totals).await
    }
    pub(super) async fn install_ops_alert_history(&mut self, path: &Path) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        install::<probes::UnownedCount>(self, &mut tx).await?;
        install::<probes::Probe>(self, &mut tx).await?;
        install::<probes::Daily>(self, &mut tx).await?;
        install::<probes::Watermark>(self, &mut tx).await?;
        install::<Event>(self, &mut tx).await?;
        install::<Silence>(self, &mut tx).await?;
        install::<Heartbeat>(self, &mut tx).await?;
        install::<SystemMetrics>(self, &mut tx).await?;
        install::<Rollup<false>>(self, &mut tx).await?;
        install::<Rollup<true>>(self, &mut tx).await?;
        install::<system_logs::Log>(self, &mut tx).await?;
        install::<system_logs::CleanupAudit>(self, &mut tx).await?;
        sqlx::query("INSERT INTO ops_system_log_manifest VALUES(1,?)")
            .bind(&self.source)
            .execute(&mut *tx)
            .await?;
        install::<ingress::Ingress>(self, &mut tx).await?;
        sqlx::query("INSERT INTO ops_ingress_manifest VALUES(1,?)")
            .bind(&self.source)
            .execute(&mut *tx)
            .await?;
        install::<RequestError>(self, &mut tx).await?;
        let reconciled: bool = sqlx::query_scalar(
            "SELECT source_rows=(SELECT count(*) FROM (
            SELECT id FROM user_error_events UNION SELECT id FROM ops_imported_errors
            UNION SELECT id FROM ops_unowned_count_errors))
            FROM legacy_error_manifest WHERE singleton=1 AND source_id=?",
        )
        .bind(&self.source)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(reconciled, "distinct historical error inventory mismatch");
        install::<detail::Detail>(self, &mut tx).await?;
        sqlx::query("INSERT INTO ops_error_detail_manifest(singleton,source_id,drilldown_captured) VALUES(1,?,1)")
            .bind(&self.source)
            .execute(&mut *tx)
            .await?;
        install::<resolution::Resolution>(self, &mut tx).await?;
        sqlx::query("INSERT INTO ops_request_manifest VALUES(1,?)")
            .bind(&self.source)
            .execute(&mut *tx)
            .await?;
        install::<moderation::Log>(self, &mut tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
