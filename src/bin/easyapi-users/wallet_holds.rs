//! Only project allowlisted accounting fields from the same PG snapshot. No provider commands.
mod reconcile;
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::Serialize;
use serde_json::Value;
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::{collections::BTreeMap, path::Path};

#[derive(Serialize)]
pub(super) struct Audit {
    holds: i64,
    allocations: i64,
    payment_refunds: i64,
    owners_with_difference: i64,
    grants_with_difference: i64,
    held_refunds_with_unallocated_bonus: i64,
}

struct Table {
    source: &'static str,
    dest: &'static str,
    fields: &'static [(&'static str, &'static str)],
}
const UUID: &str = "uuid";
const TIME: &str = "timestamp with time zone";
const POINTS: &str = "numeric(20,8)";
const CENTS: &str = "numeric(20,2)";
const RATE: &str = "numeric(5,2)";
const TABLES: [Table; 3] = [
    Table {
        source: "wallet_holds",
        dest: "legacy_wallet_holds",
        fields: &[
            (UUID, "id user_id"),
            ("character varying(32)", "purpose"),
            ("character varying(128)", "reference_id"),
            ("character varying(20)", "status"),
            (
                POINTS,
                "amount bonus_amount recharge_amount refunded_amount refunded_bonus_amount refunded_recharge_amount",
            ),
            (TIME, "created_at updated_at"),
        ],
    },
    Table {
        source: "wallet_hold_allocations",
        dest: "legacy_hold_allocations",
        fields: &[
            (UUID, "id hold_id bonus_grant_id"),
            (POINTS, "amount refunded_amount"),
            (TIME, "created_at"),
        ],
    },
    Table {
        source: "payment_refunds",
        dest: "legacy_payment_refunds",
        fields: &[
            (
                UUID,
                "id user_id order_id ?ticket_id ?wallet_hold_id ?requested_by",
            ),
            ("character varying(24)", "source"),
            ("character varying(30)", "status"),
            ("character varying(3)", "currency"),
            (
                CENTS,
                "requested_principal_amount principal_amount fee_amount refund_fee_amount gateway_amount target_principal_amount target_fee_amount target_refund_fee_amount",
            ),
            (RATE, "refund_fee_rate"),
            (
                POINTS,
                "base_points bonus_points affiliate_rebate_points bonus_expired_offset target_base_points target_bonus_points target_affiliate_points",
            ),
            (TIME, "?submitted_at ?settled_at created_at updated_at"),
        ],
    },
];

impl Table {
    fn columns(&self) -> impl Iterator<Item = (&'static str, &'static str, bool)> {
        self.fields.iter().flat_map(|&(ty, names)| {
            names
                .split_ascii_whitespace()
                .map(move |n| (ty, n.trim_start_matches('?'), !n.starts_with('?')))
        })
    }
    async fn check_shape(&self, pg: &mut PgConnection) -> Result<()> {
        let actual:Vec<(String,String,bool)>=sqlx::query_as("SELECT a.attname::text,pg_catalog.format_type(a.atttypid,a.atttypmod),a.attnotnull FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON a.attrelid=c.oid JOIN pg_catalog.pg_namespace n ON c.relnamespace=n.oid WHERE n.nspname='public' AND c.relname=$1 AND a.attnum>0 AND NOT a.attisdropped").bind(self.source).fetch_all(pg).await?;
        let map: BTreeMap<_, _> = actual
            .iter()
            .map(|(n, t, required)| (n.as_str(), (t.as_str(), *required)))
            .collect();
        ensure!(
            self.columns()
                .all(|(t, n, required)| map.get(n) == Some(&(t, required))),
            "unsupported {} accounting schema",
            self.source
        );
        Ok(())
    }
    // Names/types come exclusively from TABLES, never from documents or schema identifiers.
    fn source_query(&self) -> String {
        let cols = self
            .columns()
            .map(|(ty, n, _)| {
                if ty == TIME {
                    format!("(extract(epoch FROM {n})*1000000)::bigint AS {n}_us")
                } else {
                    format!("{n}::text AS {n}")
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "SELECT row_to_json(r)::text FROM (SELECT {cols} FROM public.{}) r",
            self.source
        )
    }
    fn insert_query(&self) -> String {
        let cols = self
            .columns()
            .map(|(t, n, _)| {
                if t == TIME {
                    format!("{n}_us")
                } else {
                    n.into()
                }
            })
            .collect::<Vec<_>>();
        let extract = cols
            .iter()
            .map(|n| format!("json_extract(?1,'$.{n}')"))
            .collect::<Vec<_>>()
            .join(",");
        let returning = cols
            .iter()
            .map(|n| format!("'{n}',{n}"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "INSERT INTO {}({}) VALUES({extract}) RETURNING json_object({returning})",
            self.dest,
            cols.join(",")
        )
    }
    fn validate(&self, v: &Value) -> Result<()> {
        for (ty, name, required) in self.columns() {
            if ty == TIME {
                let ts = &v[format!("{name}_us")];
                ensure!(
                    (!required && ts.is_null())
                        || ts
                            .as_i64()
                            .and_then(chrono::DateTime::from_timestamp_micros)
                            .is_some(),
                    "unsupported wallet accounting timestamp"
                );
            }
            if matches!(ty, POINTS | CENTS | RATE) {
                units(v, name, if ty == POINTS { 8 } else { 2 })?;
            }
        }
        let p = |name| units(v, name, 8);
        let c = |name| units(v, name, 2);
        match self.source {
            "wallet_holds" => ensure!(
                p("amount")? > 0
                    && p("amount")? == p("bonus_amount")? + p("recharge_amount")?
                    && p("refunded_amount")?
                        == p("refunded_bonus_amount")? + p("refunded_recharge_amount")?
                    && p("refunded_bonus_amount")? <= p("bonus_amount")?
                    && p("refunded_recharge_amount")? <= p("recharge_amount")?
                    && matches!(
                        v["status"].as_str(),
                        Some("held" | "released" | "captured" | "partially_refunded" | "refunded")
                    ),
                "invalid wallet hold split or state"
            ),
            "wallet_hold_allocations" => ensure!(
                p("amount")? > 0 && p("refunded_amount")? <= p("amount")?,
                "invalid hold allocation"
            ),
            "payment_refunds" => ensure!(
                v["currency"] == "CNY"
                    && c("gateway_amount")? + c("refund_fee_amount")?
                        == c("principal_amount")? + c("fee_amount")?
                    && p("bonus_expired_offset")? <= p("bonus_points")?,
                "invalid payment refund split"
            ),
            _ => unreachable!(),
        }
        Ok(())
    }
}

fn units(v: &Value, field: &str, scale: usize) -> Result<i128> {
    let s = v[field]
        .as_str()
        .context("missing wallet accounting amount")?;
    let (a, b) = s
        .split_once('.')
        .context("invalid wallet accounting amount")?;
    ensure!(
        !a.is_empty()
            && a.len() + scale <= 20
            && (a == "0" || !a.starts_with('0'))
            && b.len() == scale
            && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()),
        "invalid wallet accounting amount"
    );
    Ok(a.parse::<i128>()? * 10i128.pow(scale as u32) + b.parse::<i128>()?)
}

impl Stage {
    pub(super) async fn collect_holds(&mut self, pg: &mut PgConnection) -> Result<()> {
        let mut counts = [0; 3];
        for (i, t) in TABLES.iter().enumerate() {
            t.check_shape(pg).await?;
            let expected =
                sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM public.{}", t.source))
                    .fetch_one(&mut *pg)
                    .await?;
            let query = t.source_query();
            let mut rows = sqlx::query_scalar::<_, String>(&query).fetch(&mut *pg);
            while let Some(raw) = rows.try_next().await? {
                ensure!(
                    raw.len() <= MAX_ROW,
                    "wallet accounting frame exceeds migration bound"
                );
                self.write_frame(&format!("{}:{}", t.source, counts[i]), raw.as_bytes())?;
                counts[i] += 1;
            }
            ensure!(
                counts[i] == expected,
                "wallet accounting cursor count mismatch"
            );
        }
        let bad_order:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM public.payment_refunds r WHERE NOT EXISTS(SELECT 1 FROM public.payment_orders o WHERE o.id=r.order_id AND o.user_id=r.user_id))").fetch_one(pg).await?;
        ensure!(!bad_order, "payment refund order owner mismatch");
        self.holds = Some(counts);
        Ok(())
    }
    pub(super) async fn install_holds(&mut self, path: &Path) -> Result<Audit> {
        let counts = self.holds.take().context("missing hold snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let certified:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_grant_manifest g JOIN installation i USING(singleton) WHERE i.native_dispatch=0 AND g.source_id=?)").bind(&self.source).fetch_one(&mut *tx).await?;
        ensure!(certified, "missing matching grant snapshot");
        for (t, n) in TABLES.iter().zip(counts) {
            let insert = t.insert_query();
            for i in 0..n {
                let raw = self.read_frame(&format!("{}:{i}", t.source))?;
                let text = std::str::from_utf8(&raw)?;
                let row: Value = serde_json::from_str(text)?;
                t.validate(&row)?;
                let saved: String = sqlx::query_scalar(&insert)
                    .bind(text)
                    .fetch_one(&mut *tx)
                    .await
                    .context(
                        "cannot install wallet accounting record: check identity, owner and links",
                    )?;
                ensure!(
                    serde_json::from_str::<Value>(&saved)? == row,
                    "wallet accounting row mismatch"
                );
            }
            let got: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {}", t.dest))
                .fetch_one(&mut *tx)
                .await?;
            ensure!(got == n, "wallet accounting count mismatch");
        }
        let audit = reconcile::verify(&mut tx, counts).await?;
        audit.save(&mut tx, &self.source).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(audit)
    }
}
impl Audit {
    async fn save(&self, db: &mut SqliteConnection, src: &str) -> Result<()> {
        ensure!(sqlx::query("INSERT INTO legacy_hold_manifest(singleton,source_id,holds,allocations,payment_refunds,owners_with_difference,grants_with_difference,held_refunds_with_unallocated_bonus) VALUES(1,?,?,?,?,?,?,?)").bind(src).bind(self.holds).bind(self.allocations).bind(self.payment_refunds).bind(self.owners_with_difference).bind(self.grants_with_difference).bind(self.held_refunds_with_unallocated_bonus).execute(db).await?.rows_affected()==1,"missing hold manifest");
        Ok(())
    }
}
