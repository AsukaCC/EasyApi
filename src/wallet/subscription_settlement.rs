use super::{Amount, Balances};
use anyhow::{Context, Result, ensure};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HoldSettlement {
    Capture,
    Release,
}

impl HoldSettlement {
    pub(super) fn action(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Release => "release",
        }
    }
}

/// The caller commits assignment (or the failed order) in the same transaction.
pub async fn settle_subscription_hold(
    tx: &mut Transaction<'_, Sqlite>,
    order: &str,
    hold: &str,
    action: HoldSettlement,
) -> Result<()> {
    let mut guard = tx.begin().await?;
    match settle(&mut guard, order, hold, action).await {
        Ok(()) => {
            guard.commit().await?;
            Ok(())
        }
        Err(e) => {
            guard.rollback().await?;
            Err(e)
        }
    }
}

fn units(s: &str) -> Result<i128> {
    Ok(Amount::canonical(s)
        .context("invalid subscription wallet amount")?
        .units())
}
fn money(n: i128) -> Result<String> {
    Ok(Amount::from_units(n)
        .context("subscription wallet amount exceeds storage range")?
        .text())
}

#[derive(sqlx::FromRow)]
struct Hold {
    user_id: String,
    plan_id: String,
    amount: String,
    stock_reserved: bool,
    recharge_amount: String,
    bonus_amount: String,
    action: Option<String>,
}

async fn settle(
    db: &mut SqliteConnection,
    order: &str,
    hold: &str,
    action: HoldSettlement,
) -> Result<()> {
    let h:Hold=sqlx::query_as("SELECT h.user_id,h.plan_id,h.amount,h.stock_reserved,l.recharge_amount,l.bonus_amount,s.action
        FROM subscription_order_holds h JOIN subscription_hold_ledger l ON l.hold_id=h.id
        LEFT JOIN subscription_hold_settlements s ON s.hold_id=h.id WHERE h.id=? AND h.order_id=?")
        .bind(hold).bind(order).fetch_optional(&mut *db).await?.context("subscription hold not found")?;
    if let Some(previous) = h.action {
        ensure!(
            previous == action.action(),
            "subscription hold already settled differently"
        );
        return Ok(());
    }
    let recharge = -units(&h.recharge_amount)?;
    let bonus = -units(&h.bonus_amount)?;
    let total = units(&h.amount)?;
    ensure!(
        total > 0 && recharge >= 0 && bonus >= 0 && total == recharge + bonus,
        "inconsistent subscription hold"
    );
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(&h.user_id)
        .fetch_one(&mut *db)
        .await?;
    let [r, b, fr, fb, _] = wallet.amounts().context("invalid wallet")?;
    ensure!(
        fr.units() >= recharge && fb.units() >= bonus,
        "missing frozen wallet funds"
    );
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let allocations: Vec<Allocation> = sqlx::query_as("SELECT g.id,g.user_id,a.amount,g.remaining_amount,g.spent_amount,g.frozen_amount,g.status FROM subscription_hold_allocations a JOIN wallet_bonus_grants g ON g.id=a.grant_id WHERE a.hold_id=? ORDER BY g.id")
        .bind(hold).fetch_all(&mut *db).await?;
    settle_grants(db, allocations, &h.user_id, bonus, action, now).await?;
    let release = action == HoldSettlement::Release;
    let recharge_after = money(r.units() + if release { recharge } else { 0 })?;
    let bonus_after = money(b.units() + if release { bonus } else { 0 })?;
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?")
        .bind(&recharge_after).bind(&bonus_after).bind(money(fr.units()-recharge)?).bind(money(fb.units()-bonus)?).bind(&h.user_id).execute(&mut *db).await?;
    if !release && h.stock_reserved {
        let changed=sqlx::query("UPDATE managed_payment_plans SET stock_quantity=stock_quantity-1,updated_us=? WHERE id=? AND (stock_quantity IS NULL OR stock_quantity>0)")
            .bind(now).bind(&h.plan_id).execute(&mut *db).await?;
        ensure!(
            changed.rows_affected() == 1,
            "reserved subscription stock unavailable"
        );
    }
    let sign = if release { 1 } else { -1 };
    sqlx::query("INSERT INTO subscription_hold_settlements(id,hold_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us)
        VALUES(?,?,?,?,?,?,?,?,?,?,?)").bind(uuid::Uuid::now_v7().to_string()).bind(hold).bind(action.action()).bind(money(sign*total)?)
        .bind(money(sign*recharge)?).bind(money(sign*bonus)?).bind(wallet.recharge_balance).bind(recharge_after).bind(wallet.bonus_balance).bind(bonus_after).bind(now).execute(db).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(super) struct Allocation {
    id: String,
    user_id: String,
    amount: String,
    remaining_amount: String,
    spent_amount: String,
    frozen_amount: String,
    status: String,
}

pub(super) async fn settle_grants(
    db: &mut SqliteConnection,
    allocations: Vec<Allocation>,
    owner: &str,
    expected: i128,
    action: HoldSettlement,
    now: i64,
) -> Result<()> {
    let mut outstanding = expected;
    for g in allocations {
        let take = units(&g.amount)?;
        let frozen = units(&g.frozen_amount)? - take;
        let mut left = units(&g.remaining_amount)?;
        let mut spent = units(&g.spent_amount)?;
        ensure!(
            g.user_id == owner
                && take > 0
                && take <= outstanding
                && frozen >= 0
                && left >= 0
                && spent >= 0,
            "inconsistent frozen grant allocation"
        );
        outstanding -= take;
        let status = match action {
            HoldSettlement::Release => {
                left += take;
                if frozen > 0 { "held" } else { "active" }
            }
            HoldSettlement::Capture => {
                spent += take;
                if frozen == 0 && left == 0 {
                    "spent"
                } else {
                    g.status.as_str()
                }
            }
        };
        sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount=?,spent_amount=?,frozen_amount=?,status=?,updated_at_us=? WHERE id=?")
            .bind(money(left)?).bind(money(spent)?).bind(money(frozen)?).bind(status).bind(now).bind(g.id).execute(&mut *db).await?;
    }
    ensure!(outstanding == 0, "missing subscription grant allocations");
    Ok(())
}
