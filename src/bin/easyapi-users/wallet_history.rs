//! Read-only projections for the history modal and the bucket-level ledger.
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::wallet::Amount;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct Audit {
    records: i64,
    amount_sum: String,
    point_rows: i64,
    recharge_sum: String,
    bonus_sum: String,
}

#[derive(sqlx::FromRow, Deserialize, PartialEq)]
struct Entry {
    id: String,
    user_id: String,
    action: String,
    amount: String,
    source_id: String,
    notes: String,
    created_at_us: i64,
}

#[derive(sqlx::FromRow, Deserialize, PartialEq)]
struct Points {
    id: String,
    source_type: String,
    snapshot_version: i64,
    recharge_amount: String,
    bonus_amount: String,
    recharge_before: String,
    recharge_after: String,
    bonus_before: String,
    bonus_after: String,
}

fn exact(raw: &str) -> Result<Amount> {
    Amount::parse(raw)
        .filter(|n| n.text() == raw)
        .context("invalid historical wallet amount")
}

#[derive(Deserialize)]
struct WalletRow {
    #[serde(flatten)]
    entry: Entry,
    digest: String,
}

impl Stage {
    pub(super) async fn collect_wallet_history(
        &mut self,
        pg: &mut PgConnection,
        expected: i64,
    ) -> Result<()> {
        let shape:bool=sqlx::query_scalar("SELECT count(*)=15 FROM information_schema.columns WHERE table_schema='public' AND table_name='wallet_transactions' AND is_nullable='NO' AND ((column_name IN ('id','user_id') AND data_type='uuid') OR (column_name='action' AND data_type='character varying' AND character_maximum_length=32) OR (column_name='source_type' AND data_type='character varying' AND character_maximum_length=40) OR (column_name='source_id' AND data_type='character varying' AND character_maximum_length=128) OR (column_name IN ('amount','recharge_amount','bonus_amount','balance_before','balance_after','bonus_before','bonus_after') AND data_type='numeric' AND numeric_precision=20 AND numeric_scale=8) OR (column_name='notes' AND data_type='text') OR (column_name='created_at' AND data_type='timestamp with time zone') OR (column_name='snapshot_version' AND data_type='smallint'))").fetch_one(&mut *pg).await.context("cannot inspect wallet transaction schema")?;
        ensure!(shape, "unsupported wallet transaction schema");
        let key_column: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM information_schema.columns WHERE table_schema='public' AND table_name='wallet_transactions' AND column_name='idempotency_key' AND data_type='character varying' AND character_maximum_length=160 AND is_nullable='NO')")
            .fetch_one(&mut *pg).await?;
        ensure!(key_column, "unsupported wallet idempotency schema");
        let audit:Audit=sqlx::query_as("SELECT count(*) records, round(coalesce(sum(amount),0),8)::text amount_sum, count(*) FILTER(WHERE recharge_amount<>0) + count(*) FILTER(WHERE bonus_amount<>0) point_rows, round(coalesce(sum(recharge_amount),0),8)::text recharge_sum, round(coalesce(sum(bonus_amount),0),8)::text bonus_sum FROM public.wallet_transactions").fetch_one(&mut *pg).await.context("cannot reconcile source wallet history")?;
        ensure!(
            expected == audit.records,
            "wallet transaction inventory mismatch"
        );
        // Bound the serialized row on the server, before transferring free-form notes.
        let open = format!(
            "DECLARE wallet_rows NO SCROLL CURSOR FOR SELECT CASE WHEN octet_length(row_to_json(r)::text)<={MAX_ROW} THEN row_to_json(r)::text END FROM (SELECT id,user_id,action,amount::text,source_id,notes,(extract(epoch FROM created_at)*1000000)::bigint created_at_us, source_type,snapshot_version,recharge_amount::text,bonus_amount::text,balance_before::text recharge_before,balance_after::text recharge_after,bonus_before::text,bonus_after::text,encode(sha256(convert_to(idempotency_key,'UTF8')),'hex') digest FROM public.wallet_transactions) r"
        );
        sqlx::query(&open)
            .execute(&mut *pg)
            .await
            .context("cannot open wallet history cursor")?;
        let mut n = 0i64;
        loop {
            let batch: Vec<Option<String>> =
                sqlx::query_scalar("FETCH FORWARD 16 FROM wallet_rows")
                    .fetch_all(&mut *pg)
                    .await
                    .context("cannot read wallet history")?;
            if batch.is_empty() {
                break;
            }
            for raw in batch {
                let raw =
                    Zeroizing::new(raw.context("wallet history row exceeds migration bound")?);
                self.write_frame(&format!("wallet-history:{n}"), raw.as_bytes())?;
                n += 1;
            }
        }
        sqlx::query("CLOSE wallet_rows").execute(pg).await?;
        ensure!(n == expected, "incomplete wallet history cursor");
        self.wallet_history = Some(audit);
        Ok(())
    }

    pub(super) async fn install_wallet_history(&mut self, path: &Path) -> Result<Audit> {
        let audit = self
            .wallet_history
            .take()
            .context("missing wallet history snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let mut sum = Amount::default();
        let (mut recharge, mut bonus, mut point_rows) =
            (Amount::default(), Amount::default(), 0i64);
        for n in 0..audit.records {
            let frame = self.read_frame(&format!("wallet-history:{n}"))?;
            let WalletRow { entry: r, digest } =
                serde_json::from_slice(&frame).context("invalid wallet history frame")?;
            let p: Points = serde_json::from_slice(&frame).context("invalid point change frame")?;
            ensure!(
                chrono::DateTime::from_timestamp_micros(r.created_at_us).is_some(),
                "wallet history time out of range"
            );
            let saved:Entry=sqlx::query_as("INSERT INTO legacy_wallet_history(id,user_id,action,amount,source_id,notes,created_at_us) VALUES(?,?,?,?,?,?,?) RETURNING id,user_id,action,amount,source_id,notes,created_at_us")
                .bind(&r.id).bind(&r.user_id).bind(&r.action).bind(&r.amount).bind(&r.source_id).bind(&r.notes).bind(r.created_at_us).fetch_one(&mut *tx).await.context("cannot install wallet history: check UUID and owner")?;
            ensure!(saved == r, "wallet history row mismatch");
            let digest = hex::decode(digest).context("invalid wallet idempotency digest")?;
            let stored: (Vec<u8>,String) = sqlx::query_as("INSERT INTO legacy_wallet_idempotency(digest,transaction_id) VALUES(?,?) RETURNING digest,transaction_id")
                .bind(&digest).bind(&r.id).fetch_one(&mut *tx).await.context("cannot install wallet idempotency record")?;
            ensure!(
                stored.0 == digest && stored.1 == r.id,
                "wallet idempotency readback mismatch"
            );
            sum.add(exact(&saved.amount)?)
                .context("wallet history sum out of range")?;
            let saved:Points=sqlx::query_as("INSERT INTO legacy_point_details(id,source_type,snapshot_version,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after) VALUES(?,?,?,?,?,?,?,?,?) RETURNING *")
                .bind(&p.id).bind(&p.source_type).bind(p.snapshot_version).bind(&p.recharge_amount).bind(&p.bonus_amount).bind(&p.recharge_before).bind(&p.recharge_after).bind(&p.bonus_before).bind(&p.bonus_after).fetch_one(&mut *tx).await.context("cannot install point change details")?;
            ensure!(saved == p, "point change detail mismatch");
            for value in [
                &saved.recharge_before,
                &saved.recharge_after,
                &saved.bonus_before,
                &saved.bonus_after,
            ] {
                exact(value)?;
            }
            for (sum, raw) in [
                (&mut recharge, &saved.recharge_amount),
                (&mut bonus, &saved.bonus_amount),
            ] {
                let n = exact(raw)?;
                point_rows += i64::from(n != Amount::default());
                sum.add(n).context("point change sum out of range")?;
            }
        }
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_wallet_history")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            count == audit.records && sum.text() == audit.amount_sum,
            "wallet history count or amount mismatch"
        );
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_wallet_idempotency")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(receipts == count, "wallet idempotency count mismatch");
        sqlx::query("INSERT INTO legacy_wallet_history_manifest(singleton,source_id,records,amount_sum) VALUES(1,?,?,?)").bind(&self.source).bind(count).bind(&audit.amount_sum).execute(&mut *tx).await?;
        let details: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_point_details")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            details == count
                && point_rows == audit.point_rows
                && recharge.text() == audit.recharge_sum
                && bonus.text() == audit.bonus_sum,
            "point change count or amount mismatch"
        );
        sqlx::query("INSERT INTO legacy_point_manifest(singleton,source_id,records,point_rows,recharge_sum,bonus_sum) VALUES(1,?,?,?,?,?)").bind(&self.source).bind(details).bind(point_rows).bind(&audit.recharge_sum).bind(&audit.bonus_sum).execute(&mut *tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(audit)
    }
}
