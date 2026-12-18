//! Offline admin history only. The two sides reconcile tombstones and unlinked audit events too.
mod projection;
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use projection::TABLES;
use serde::Serialize;
use sqlx::{Connection, PgConnection};
use std::path::Path;

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub(super) struct Audit {
    orders: i64,
    archived_orders: i64,
    recharge_orders: i64,
    paid_recharge_orders: i64,
    audit_logs: i64,
    unlinked_audit_logs: i64,
}
impl Stage {
    pub(super) async fn collect_orders(&mut self, pg: &mut PgConnection) -> Result<()> {
        let mut streamed = [0; 2];
        for (t, count) in TABLES.iter().zip(&mut streamed) {
            let query = t.select(pg).await?;
            let mut rows = sqlx::query_scalar::<_, String>(&query).fetch(&mut *pg);
            while let Some(raw) = rows.try_next().await? {
                ensure!(
                    raw.len() <= MAX_ROW,
                    "payment history frame exceeds migration bound"
                );
                self.write_frame(&format!("{}:{count}", t.table), raw.as_bytes())?;
                *count += 1;
            }
        }
        let audit:Audit=sqlx::query_as("SELECT count(*) orders,count(deleted_at) archived_orders,
            count(*) FILTER (WHERE order_type='balance') recharge_orders,
            count(paid_at) FILTER (WHERE order_type='balance') paid_recharge_orders,(SELECT count(*) FROM public.payment_audit_logs) audit_logs,(SELECT count(*) FROM public.payment_audit_logs a WHERE NOT EXISTS(SELECT 1 FROM public.payment_orders o WHERE o.id=a.order_id)) unlinked_audit_logs FROM public.payment_orders").fetch_one(&mut *pg).await?;
        ensure!(
            streamed == [audit.orders, audit.audit_logs],
            "payment history cursor count mismatch"
        );
        self.orders = Some(audit);
        Ok(())
    }
    pub(super) async fn install_orders(&mut self, path: &Path, store: &Store) -> Result<Audit> {
        let audit = self
            .orders
            .take()
            .context("missing payment history snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let certified: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_hold_manifest WHERE singleton=1 AND source_id=?)",
        )
        .bind(&self.source)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(certified, "missing matching payment refund snapshot");
        for (t, n) in TABLES.iter().zip([audit.orders, audit.audit_logs]) {
            for i in 0..n {
                let raw = self.read_frame(&format!("{}:{i}", t.table))?;
                let row: serde_json::Value = serde_json::from_slice(&raw)?;
                let source_paid_us = row["paid_at"].as_i64();
                let (doc, created, deleted) = t.project(row, &self.source)?;
                store
                    .import_payment_history_record(&mut tx, t.kind, &doc, created, deleted)
                    .await?;
                if t.kind == "order" && doc["order_type"] == "balance" {
                    let matched: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM payment_report_dates
                         WHERE order_id=? AND ready=1 AND paid_us IS ?)",
                    )
                    .bind(doc["id"].as_str().context("missing payment order id")?)
                    .bind(source_paid_us)
                    .fetch_one(&mut *tx)
                    .await?;
                    ensure!(matched, "payment report date reconciliation mismatch");
                }
            }
        }
        let saved:Audit=sqlx::query_as("SELECT count(*) orders,count(deleted_us) archived_orders,
            (SELECT count(*) FROM payment_report_dates WHERE ready=1) recharge_orders,
            (SELECT count(paid_us) FROM payment_report_dates WHERE ready=1) paid_recharge_orders,(SELECT count(*) FROM payment_history_records WHERE kind='audit') audit_logs,(SELECT count(*) FROM payment_history_records a WHERE a.kind='audit' AND NOT EXISTS(SELECT 1 FROM payment_history_records o WHERE o.kind='order' AND o.id=a.parent)) unlinked_audit_logs FROM payment_history_records WHERE kind='order'").fetch_one(&mut *tx).await?;
        ensure!(audit == saved, "payment history reconciliation mismatch");
        let bad:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payment_history_records o WHERE o.kind='order' AND NOT EXISTS(SELECT 1 FROM users u WHERE u.id=o.parent)) OR EXISTS(SELECT 1 FROM legacy_payment_refunds r WHERE NOT EXISTS(SELECT 1 FROM payment_history_records o WHERE o.kind='order' AND o.id=r.order_id AND o.parent=r.user_id))").fetch_one(&mut *tx).await?;
        ensure!(!bad, "payment history owner mismatch");
        sqlx::query("INSERT INTO legacy_payment_order_manifest(singleton,source_id,orders,archived_orders,audit_logs,unlinked_audit_logs) VALUES(1,?,?,?,?,?)").bind(&self.source).bind(audit.orders).bind(audit.archived_orders).bind(audit.audit_logs).bind(audit.unlinked_audit_logs).execute(&mut *tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(audit)
    }
}
