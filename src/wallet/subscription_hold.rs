use super::{Amount, Balances, debit::allocate_grants};
use anyhow::{Context, Result, ensure};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};

/// Called by the order writer after inserting its PAID order in the same immediate transaction.
pub async fn reserve_subscription_order(
    tx: &mut Transaction<'_, Sqlite>,
    owner: &str,
    order: &str,
    trade: &str,
    plan: &str,
) -> Result<String> {
    let mut guard = tx.begin().await?;
    match reserve(&mut guard, owner, order, trade, plan).await {
        Ok(id) => {
            guard.commit().await?;
            Ok(id)
        }
        Err(e) => {
            guard.rollback().await?;
            Err(e)
        }
    }
}

async fn reserve(
    db: &mut SqliteConnection,
    owner: &str,
    order: &str,
    trade: &str,
    plan: &str,
) -> Result<String> {
    if let Some((id, user_id, trade_no, plan_id)) =
        sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT id,user_id,trade_no,plan_id FROM subscription_order_holds WHERE order_id=?",
        )
        .bind(order)
        .fetch_optional(&mut *db)
        .await?
    {
        ensure!(
            user_id == owner && trade_no == trade && plan_id == plan,
            "conflicting subscription order hold"
        );
        return Ok(id);
    }
    let eligible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payment_history_records r WHERE kind='order' AND r.id=? AND parent=? AND trade_no=? AND status='PAID'
        AND order_type='subscription' AND payment_type='wallet' AND deleted_us IS NULL
        AND NOT EXISTS(SELECT 1 FROM legacy_order_inventory WHERE id=r.id)
        AND NOT EXISTS(SELECT 1 FROM legacy_wallet_holds WHERE reference_id=r.id AND purpose='subscription_order'))")
        .bind(order).bind(owner).bind(trade).fetch_one(&mut *db).await?;
    ensure!(
        eligible && !trade.is_empty(),
        "missing new wallet subscription order"
    );
    let (price,stock,frozen):(String,Option<i64>,i64)=sqlx::query_as("SELECT price,stock_quantity,stock_frozen FROM admin_payment_plan_catalog WHERE id=? AND for_sale=1")
        .bind(plan).fetch_optional(&mut *db).await?.context("plan not available")?;
    ensure!(
        stock.is_none_or(|n| n > frozen),
        "subscription plan is sold out"
    );
    let units = crate::groups::point_units(&price, 8)
        .ok()
        .context("invalid subscription price")?;
    let amount = Amount::from_units(units)
        .filter(|n| *n > Amount::default())
        .context("invalid subscription price")?;
    let wallet:Balances=sqlx::query_as("SELECT w.* FROM wallet_balances w JOIN users u ON u.id=w.user_id WHERE w.user_id=? AND u.deleted_at IS NULL AND u.status='active'")
        .bind(owner).fetch_one(&mut *db).await?;
    let [recharge, bonus, held_recharge, held_bonus, _] =
        wallet.amounts().context("invalid wallet")?;
    ensure!(
        recharge.units() + bonus.units() >= units,
        "insufficient platform points"
    );
    let id = uuid::Uuid::now_v7().to_string();
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    sqlx::query("INSERT INTO subscription_order_holds(id,order_id,user_id,plan_id,trade_no,amount,stock_reserved,created_at_us) VALUES(?,?,?,?,?,?,?,?)")
        .bind(&id).bind(order).bind(owner).bind(plan).bind(trade).bind(amount.text()).bind(stock.is_some()).bind(now).execute(&mut *db).await?;
    let from_bonus = allocate_grants(
        db,
        owner,
        amount.min(bonus.positive()),
        now,
        Some(super::debit::GrantHold::Subscription(&id)),
    )
    .await?;
    let from_recharge = units - from_bonus.units();
    let money = |n| {
        Amount::from_units(n)
            .map(Amount::text)
            .context("wallet hold amount out of range")
    };
    let recharge_after = money(recharge.units() - from_recharge)?;
    let bonus_after = money(bonus.units() - from_bonus.units())?;
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?")
        .bind(&recharge_after).bind(&bonus_after).bind(money(held_recharge.units()+from_recharge)?).bind(money(held_bonus.units()+from_bonus.units())?).bind(owner).execute(&mut *db).await?;
    sqlx::query("INSERT INTO subscription_hold_ledger(id,hold_id,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after) VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&id).bind(money(-units)?).bind(money(-from_recharge)?).bind(money(-from_bonus.units())?)
        .bind(wallet.recharge_balance).bind(recharge_after).bind(wallet.bonus_balance).bind(bonus_after).execute(db).await?;
    Ok(id)
}
