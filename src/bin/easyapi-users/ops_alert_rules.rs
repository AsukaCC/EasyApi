//! The full snapshot replaces installer defaults only on a pristine candidate.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, path::Path};

const TABLE: &str = "ops_alert_rules";
#[derive(Serialize, Deserialize, sqlx::FromRow, PartialEq)]
struct Rule {
    id: String,
    name: String,
    description: Option<String>,
    enabled: bool,
    severity: String,
    metric_type: String,
    operator: String,
    threshold: f64,
    window_minutes: i64,
    sustained_minutes: i64,
    cooldown_minutes: i64,
    notify_email: bool,
    filters: Option<String>,
    last_triggered_us: Option<i64>,
    created_us: i64,
    updated_us: i64,
}
impl Stage {
    pub(super) async fn collect_ops_alert_rules(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
    ) -> Result<()> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.ops_alert_rules")
            .fetch_one(&mut *pg)
            .await?;
        self.write_frame(TABLE, &count.to_be_bytes())?;
        let mut rows=sqlx::query_as::<_,Rule>("SELECT id::text,name,description,enabled,severity,metric_type,operator,threshold,
            window_minutes::bigint,sustained_minutes::bigint,cooldown_minutes::bigint,notify_email,filters::text,
            (extract(epoch from last_triggered_at)*1000000)::bigint AS last_triggered_us,
            (extract(epoch from created_at)*1000000)::bigint AS created_us,
            (extract(epoch from updated_at)*1000000)::bigint AS updated_us FROM public.ops_alert_rules ORDER BY id").fetch(pg);
        let mut n = 0;
        while let Some(rule) = rows.try_next().await? {
            ensure!(
                rule.threshold.is_finite(),
                "unsupported historical alert threshold"
            );
            let bytes = zeroize::Zeroizing::new(serde_cbor_2::to_vec(&rule)?);
            self.write_document(&format!("{TABLE}:{n}"), &bytes)?;
            n += 1;
        }
        ensure!(n == count, "alert rule source count mismatch");
        totals.insert(TABLE.into(), count);
        Ok(())
    }
    pub(super) async fn install_ops_alert_rules(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(self.read_frame(TABLE)?.as_slice().try_into()?);
        let mut db = open_copy(path).await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let pristine: bool =
            sqlx::query_scalar("SELECT pristine FROM ops_alert_rule_origin WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            pristine,
            "candidate contains a previously edited or imported alert rule set"
        );
        sqlx::query("DELETE FROM ops_alert_rules")
            .execute(&mut *tx)
            .await?;
        for n in 0..count {
            let bytes = self.read_document(&format!("{TABLE}:{n}"))?;
            let rule: Rule = serde_cbor_2::from_slice(&bytes)?;
            let saved:Rule=sqlx::query_as("INSERT INTO ops_alert_rules(id,name,description,enabled,severity,metric_type,operator,threshold,
                window_minutes,sustained_minutes,cooldown_minutes,notify_email,filters,last_triggered_us,created_us,updated_us)
                VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *")
                .bind(&rule.id).bind(&rule.name).bind(&rule.description).bind(rule.enabled)
                .bind(&rule.severity).bind(&rule.metric_type).bind(&rule.operator).bind(rule.threshold)
                .bind(rule.window_minutes).bind(rule.sustained_minutes).bind(rule.cooldown_minutes)
                .bind(rule.notify_email).bind(&rule.filters).bind(rule.last_triggered_us)
                .bind(rule.created_us).bind(rule.updated_us).fetch_one(&mut *tx).await?;
            ensure!(rule == saved, "historical alert rule mismatch");
        }
        let actual: i64 = sqlx::query_scalar("SELECT count(*) FROM ops_alert_rules")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(actual == count, "alert rule candidate count mismatch");
        sqlx::query("UPDATE ops_alert_rule_origin SET pristine=0 WHERE singleton=1")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
