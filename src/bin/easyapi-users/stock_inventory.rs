//! Reconcile the opening stock against all reservations, including tombstoned orders.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::{Connection, PgConnection};
use std::path::Path;

const DETAILS: super::receipt_table::ReceiptTable = super::receipt_table::ReceiptTable {
    name: "subscription_plans",
    frame: "plan-details",
    schema_error: "unexpected subscription plan schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("group_id", "group_id", "uuid", false),
        ("name", "name", "varchar", false),
        ("description", "description", "text", false),
        ("price", "price", "numeric", false),
        ("original_price", "original_price", "numeric", true),
        ("currency", "currency", "varchar", false),
        ("validity_days", "validity_days", "int4", false),
        ("validity_unit", "validity_unit", "varchar", false),
        ("reset_card_count", "reset_card_count", "int4", false),
        (
            "reset_card_validity_days",
            "reset_card_validity_days",
            "int4",
            false,
        ),
        ("features", "features", "text", false),
        ("product_name", "product_name", "varchar", false),
        ("for_sale", "for_sale", "bool", false),
        ("sort_order", "sort_order", "int4", false),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub(super) struct Audit {
    plans: i64,
    orders: i64,
    reserved: i64,
    orphan_reservations: i64,
    plans_with_difference: i64,
}

fn counts(plans: &str, orders: &str) -> String {
    format!("WITH reservations AS (SELECT plan_id,count(*) n FROM {orders} WHERE inventory_status='RESERVED' GROUP BY plan_id)
        SELECT (SELECT count(*) FROM {plans}) plans, (SELECT count(*) FROM {orders}) orders,
            (SELECT count(*) FROM {orders} WHERE inventory_status='RESERVED') reserved,
            (SELECT count(*) FROM {orders} o WHERE o.inventory_status='RESERVED' AND NOT EXISTS(SELECT 1 FROM {plans} p WHERE p.id=o.plan_id)) orphan_reservations,
            (SELECT count(*) FROM {plans} p LEFT JOIN reservations r ON p.id=r.plan_id WHERE p.stock_frozen<>coalesce(r.n,0)) plans_with_difference")
}

type Plan = (String, Option<i32>, i32);
type Order = (
    String,
    Option<String>,
    String,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

impl Stage {
    pub(super) async fn collect_stock(&mut self, pg: &mut PgConnection) -> Result<()> {
        // The order id, plan_id and inventory_status types were checked by collect_orders.
        let shape: bool = sqlx::query_scalar("SELECT count(*)=6 FROM information_schema.columns WHERE table_schema='public' AND (
            (table_name='subscription_plans' AND ((column_name='id' AND data_type='uuid' AND is_nullable='NO')
            OR (column_name='stock_quantity' AND data_type='integer' AND is_nullable='YES')
            OR (column_name='stock_frozen' AND data_type='integer' AND is_nullable='NO')))
            OR (table_name='payment_orders' AND column_name IN ('inventory_reserved_at','inventory_consumed_at','inventory_released_at') AND data_type='timestamp with time zone' AND is_nullable='YES'))").fetch_one(&mut *pg).await?;
        ensure!(shape, "unsupported subscription inventory schema");
        DETAILS.check_required_columns(pg).await?;
        let audit: Audit = sqlx::query_as(&counts(
            "public.subscription_plans",
            "public.payment_orders",
        ))
        .fetch_one(&mut *pg)
        .await?;
        {
            let mut rows = sqlx::query_as::<_,Plan>("SELECT id::text, stock_quantity,stock_frozen FROM public.subscription_plans ORDER BY id").fetch(&mut *pg);
            let mut n = 0;
            while let Some(row) = rows.try_next().await? {
                self.write_frame(&format!("plan-stock:{n}"), &serde_json::to_vec(&row)?)?;
                n += 1;
            }
            ensure!(n == audit.plans, "stock plan cursor mismatch");
        }
        let mut rows = sqlx::query_as::<_,Order>("SELECT id::text,plan_id::text,inventory_status,
            (extract(epoch FROM inventory_reserved_at)*1000000)::bigint,(extract(epoch FROM inventory_consumed_at)*1000000)::bigint,(extract(epoch FROM inventory_released_at)*1000000)::bigint
            FROM public.payment_orders ORDER BY id").fetch(&mut *pg);
        let mut n = 0;
        while let Some(row) = rows.try_next().await? {
            self.write_frame(&format!("order-inventory:{n}"), &serde_json::to_vec(&row)?)?;
            n += 1;
        }
        ensure!(n == audit.orders, "stock order cursor mismatch");
        drop(rows);
        DETAILS.collect(pg, self, audit.plans).await?;
        self.stock = Some(audit);
        Ok(())
    }

    pub(super) async fn install_stock(&mut self, path: &Path) -> Result<Audit> {
        let audit = self.stock.take().context("missing stock snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let certified: Option<i64> = sqlx::query_scalar(
            "SELECT orders FROM legacy_payment_order_manifest WHERE singleton=1 AND source_id=?",
        )
        .bind(&self.source)
        .fetch_optional(&mut *tx)
        .await?;
        ensure!(
            certified == Some(audit.orders),
            "stock and order snapshots disagree"
        );
        for i in 0..audit.plans {
            let row: Plan = serde_json::from_slice(&self.read_frame(&format!("plan-stock:{i}"))?)?;
            let saved:Plan=sqlx::query_as("INSERT INTO legacy_plan_stock(id,stock_quantity,stock_frozen) VALUES(?,?,?) RETURNING id,stock_quantity,stock_frozen")
                .bind(&row.0).bind(row.1).bind(row.2).fetch_one(&mut *tx).await?;
            ensure!(row == saved, "stock plan readback mismatch");
        }
        for i in 0..audit.orders {
            let row: Order =
                serde_json::from_slice(&self.read_frame(&format!("order-inventory:{i}"))?)?;
            let saved:Order=sqlx::query_as("INSERT INTO legacy_order_inventory(id,plan_id,inventory_status,reserved_us,consumed_us,released_us) VALUES(?,?,?,?,?,?) RETURNING id,plan_id,inventory_status,reserved_us,consumed_us,released_us")
                .bind(&row.0).bind(&row.1).bind(&row.2).bind(row.3).bind(row.4).bind(row.5).fetch_one(&mut *tx).await?;
            ensure!(row == saved, "order inventory readback mismatch");
        }
        DETAILS
            .install_into(&mut tx, self, audit.plans, "payment_plan_details")
            .await?;
        let saved: Audit = sqlx::query_as(&counts("legacy_plan_stock", "legacy_order_inventory"))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(saved == audit, "stock inventory reconciliation mismatch");
        sqlx::query("INSERT INTO legacy_stock_manifest(singleton,source_id,plans,orders,reserved,orphan_reservations,plans_with_difference) VALUES(1,?,?,?,?,?,?)")
            .bind(&self.source).bind(audit.plans).bind(audit.orders).bind(audit.reserved).bind(audit.orphan_reservations).bind(audit.plans_with_difference).execute(&mut *tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(audit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Seek;

    #[tokio::test]
    async fn a_late_stock_conflict_leaves_no_partial_rows_and_can_be_retried() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("candidate.sqlite");
        let source = uuid::Uuid::now_v7();
        let mut db = crate::archive::empty_copy(&path).await?;
        sqlx::query("INSERT INTO legacy_payment_order_manifest VALUES(1,?,1,0,0,0)")
            .bind(source.to_string())
            .execute(&mut db)
            .await?;
        sqlx::query("INSERT INTO payment_history_records VALUES('order','real','owner',0,NULL,'PENDING','subscription','','','','',X'1234')").execute(&mut db).await?;
        for (id, detail_id, orphan_count, should_succeed) in [
            ("missing", "plan", 0, false),
            ("real", "absent-plan", 0, false),
            ("real", "plan", 1, false),
            ("real", "plan", 0, true),
        ] {
            let mut stage = Stage::open(&path, source, false, crate::Mode::RehearseKeys)?;
            stage.stock = Some(Audit {
                plans: 1,
                orders: 1,
                reserved: 1,
                orphan_reservations: orphan_count,
                plans_with_difference: 0,
            });
            stage.write_frame("plan-stock:0", br#"["plan",2,1]"#)?;
            stage.write_frame(
                "order-inventory:0",
                &serde_json::to_vec(&(id, "plan", "RESERVED", 0, None::<i64>, None::<i64>))?,
            )?;
            let detail = serde_json::json!([
                detail_id, "group", "test", "", "2.50", null, "", 30, "day", 0, 30, "", "", 1, 0,
                1, 2
            ]);
            stage.write_frame("plan-details:0", &serde_json::to_vec(&detail)?)?;
            stage.spool.rewind()?;
            assert_eq!(stage.install_stock(&path).await.is_ok(), should_succeed);
            let counts:(i64,i64,i64,i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM legacy_plan_stock),(SELECT count(*) FROM payment_plan_details),(SELECT count(*) FROM legacy_order_inventory),(SELECT count(*) FROM legacy_stock_manifest),hex(envelope) FROM payment_history_records").fetch_one(&mut db).await?;
            let n = i64::from(should_succeed);
            assert_eq!(counts, (n, n, n, n, "1234".to_owned()));
        }
        Ok(())
    }
}
