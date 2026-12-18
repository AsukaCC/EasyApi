use super::{Context, HoldSettlement, Result, Sqlite, Transaction, ensure, money, settle, units};
use crate::wallet::settle_imported_affiliate_hold;
use sqlx::Acquire;

pub async fn settle_imported_affiliate_reversal(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    owner: &str,
    action: HoldSettlement,
) -> Result<()> {
    let mut guard = tx.begin().await?;
    match apply(&mut guard, refund, order, owner, action).await {
        Ok(()) => {
            guard.commit().await?;
            Ok(())
        }
        Err(error) => {
            guard.rollback().await?;
            Err(error)
        }
    }
}

async fn apply(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    owner: &str,
    action: HoldSettlement,
) -> Result<()> {
    let (amount,status):(String,String)=sqlx::query_as("SELECT r.affiliate_rebate_points,r.status FROM legacy_payment_refunds r JOIN payment_history_records o ON o.kind='order' AND o.id=r.order_id AND o.parent=r.user_id WHERE r.id=? AND r.order_id=? AND r.user_id=?")
        .bind(refund).bind(order).bind(owner).fetch_one(&mut **tx).await?;
    let target = units(&amount)?;
    ensure!(target >= 0, "invalid imported affiliate amount");
    let prior:Option<(String,bool,bool,bool)>=sqlx::query_as("SELECT inviter_id,order_id=? AND amount=? AND imported=1,released,reverse_ledger_id IS NOT NULL FROM affiliate_refund_reservations WHERE refund_id=?")
        .bind(order).bind(&amount).bind(refund).fetch_optional(&mut **tx).await?;
    if let Some((_, matches, released, captured)) = prior {
        ensure!(
            matches && released != captured && captured == (action == HoldSettlement::Capture),
            "conflicting imported affiliate settlement"
        );
        return Ok(());
    }
    ensure!(
        matches!(status.as_str(), "RESERVED" | "SUBMITTING" | "PENDING"),
        "imported refund not active"
    );
    if target == 0 {
        let has_hold:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_wallet_holds WHERE purpose='affiliate_refund' AND reference_id=?)").bind(refund).fetch_one(&mut **tx).await?;
        ensure!(!has_hold, "unexpected imported affiliate hold");
        return Ok(());
    }
    let rows:Vec<(String,String,String)>=sqlx::query_as("SELECT id,user_id,reserved_reversal_amount FROM user_affiliate_ledger WHERE source_order_id=? AND action='accrue' ORDER BY created_us,id")
        .bind(order).fetch_all(&mut **tx).await?;
    let inviter = rows
        .first()
        .context("missing imported affiliate accrual")?
        .1
        .clone();
    let mut left = target;
    let mut allocations = Vec::new();
    for (ledger, user, reserved) in rows {
        ensure!(user == inviter, "multiple inviters for imported order");
        let claimed:Vec<String>=sqlx::query_scalar("SELECT a.amount FROM affiliate_refund_allocations a JOIN affiliate_refund_reservations r USING(refund_id) WHERE a.ledger_id=? AND r.released=0 AND r.reverse_ledger_id IS NULL")
            .bind(&ledger).fetch_all(&mut **tx).await?;
        let mut free = units(&reserved)?;
        for claim in claimed {
            let part = units(&claim)?;
            ensure!(
                part > 0 && part <= free,
                "invalid attributed affiliate reservation"
            );
            free -= part;
        }
        ensure!(free >= 0, "invalid imported affiliate reserve");
        let part = free.min(left);
        if part > 0 {
            allocations.push((ledger, part));
            left -= part;
        }
        if left == 0 {
            break;
        }
    }
    ensure!(left == 0, "incomplete imported affiliate reservation");
    let held = settle_imported_affiliate_hold(tx, refund, order, owner, &inviter, action).await?;
    sqlx::query("INSERT INTO affiliate_refund_reservations(refund_id,order_id,inviter_id,amount,wallet_target,imported) VALUES(?,?,?,?,?,1)")
        .bind(refund).bind(order).bind(inviter).bind(amount).bind(held.text()).execute(&mut **tx).await?;
    for (ledger, part) in allocations {
        sqlx::query(
            "INSERT INTO affiliate_refund_allocations(refund_id,ledger_id,amount) VALUES(?,?,?)",
        )
        .bind(refund)
        .bind(ledger)
        .bind(money(part)?)
        .execute(&mut **tx)
        .await?;
    }
    settle(tx, refund, order, action, Some(held)).await?;
    Ok(())
}
