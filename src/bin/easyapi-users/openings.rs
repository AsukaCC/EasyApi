use super::stage::Stats;
use anyhow::{Context, Result, anyhow, ensure};
use easyapi::wallet::{Amount, Balances};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(super) fn from_source(row: &Value) -> Result<Balances> {
    let text = |name: &str| -> Result<String> {
        let n = row
            .get(name)
            .and_then(Value::as_number)
            .context("missing source wallet field")?;
        Ok(Amount::parse(&n.to_string())
            .context("invalid source wallet precision")?
            .text())
    };
    let source = Balances {
        recharge_balance: text("recharge_balance")?,
        bonus_balance: text("bonus_balance")?,
        frozen_recharge_balance: text("frozen_recharge_balance")?,
        frozen_bonus_balance: text("frozen_bonus_balance")?,
        total_recharged: text("total_recharged")?,
    };
    ensure!(source.amounts().is_some(), "invalid source wallet buckets");
    Ok(source)
}

pub(super) async fn pending(db: &mut SqliteConnection, id: &str) -> Result<Option<Balances>> {
    sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged FROM wallet_balances WHERE staged_id=? AND user_id IS NULL")
        .bind(id).fetch_optional(db).await.context("cannot read pending wallet")
}

// Caller authenticated the entire staged user against the same PG snapshot as the independent sums.
pub(super) async fn prepare(
    db: &mut SqliteConnection,
    id: &str,
    row: &Value,
    sums: &mut [Amount; 5],
    stats: &mut Stats,
) -> Result<()> {
    let source = from_source(row)?;
    let inserted=sqlx::query("INSERT INTO wallet_balances(staged_id,recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged) VALUES (?,?,?,?,?,?) ON CONFLICT(staged_id) DO NOTHING")
        .bind(id).bind(&source.recharge_balance).bind(&source.bonus_balance).bind(&source.frozen_recharge_balance).bind(&source.frozen_bonus_balance).bind(&source.total_recharged)
        .execute(&mut *db).await.context("cannot prepare pending wallet")?.rows_affected();
    let stored = pending(db, id).await?.context("missing pending wallet")?;
    if stored != source {
        stats.conflicts += 1;
        return Ok(());
    }
    accumulate(sums, &stored)?;
    if inserted == 1 {
        stats.inserted += 1;
    } else {
        stats.unchanged += 1;
    }
    Ok(())
}

pub(super) fn accumulate(sums: &mut [Amount; 5], wallet: &Balances) -> Result<()> {
    for (sum, amount) in sums
        .iter_mut()
        .zip(wallet.amounts().context("invalid stored wallet")?)
    {
        sum.add(amount)
            .ok_or_else(|| anyhow!("wallet total overflow"))?;
    }
    Ok(())
}
