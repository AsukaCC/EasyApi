use super::{
    Amount, HoldSettlement, RefundHold, capture_affiliate_reservation,
    release_affiliate_reservation, reserve_affiliate_reversal, reserve_refund_points,
    settle_refund_points,
};
use anyhow::{Result, ensure};
use sqlx::{Acquire, Sqlite, Transaction};

#[derive(Debug, PartialEq, Eq)]
pub struct RefundFunds {
    pub wallet_hold_id: Option<String>,
    pub inviter_id: Option<String>,
}

pub async fn settle_refund_funds(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    owner: &str,
    action: HoldSettlement,
) -> Result<()> {
    let mut guard = tx.begin().await?;
    let result = settle(&mut guard, refund, order, owner, action).await;
    match result {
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

async fn settle(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    owner: &str,
    action: HoldSettlement,
) -> Result<()> {
    let (hold,affiliate,prior):(Option<String>,Option<String>,Option<String>)=sqlx::query_as(
        "SELECT wallet_hold_id,affiliate_refund_id,settlement FROM refund_fund_reservations WHERE refund_id=? AND order_id=? AND user_id=?")
        .bind(refund).bind(order).bind(owner).fetch_one(&mut **tx).await?;
    if let Some(prior) = prior {
        ensure!(
            prior == action.action(),
            "refund funds already settled differently"
        );
        return Ok(());
    }
    if let Some(hold) = hold {
        settle_refund_points(tx, refund, &hold, action).await?;
    }
    if affiliate.is_some() {
        match action {
            HoldSettlement::Capture => {
                capture_affiliate_reservation(tx, refund, order).await?;
            }
            HoldSettlement::Release => release_affiliate_reservation(tx, refund, order).await?,
        }
    }
    sqlx::query("UPDATE refund_fund_reservations SET settlement=? WHERE refund_id=?")
        .bind(action.action())
        .bind(refund)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The caller commits the order, refund request and fund reservation together.
pub async fn reserve_refund_funds(
    tx: &mut Transaction<'_, Sqlite>,
    hold: &RefundHold<'_>,
    affiliate: Amount,
) -> Result<RefundFunds> {
    let mut guard = tx.begin().await?;
    match reserve(&mut guard, hold, affiliate).await {
        Ok(funds) => {
            guard.commit().await?;
            Ok(funds)
        }
        Err(error) => {
            guard.rollback().await?;
            Err(error)
        }
    }
}

async fn reserve(
    tx: &mut Transaction<'_, Sqlite>,
    hold: &RefundHold<'_>,
    affiliate: Amount,
) -> Result<RefundFunds> {
    let prior = sqlx::query_as::<_, (bool, Option<String>, Option<String>)>(
        "SELECT r.order_id=? AND r.user_id=? AND r.fingerprint=? AND r.source_grant_id IS ?
            AND r.base_points=? AND r.bonus_points=? AND r.expired_offset=? AND r.affiliate_points=?,
            r.wallet_hold_id,a.inviter_id
         FROM refund_fund_reservations r LEFT JOIN affiliate_refund_reservations a ON a.refund_id=r.affiliate_refund_id
         WHERE r.refund_id=?")
        .bind(hold.order_id).bind(hold.user_id).bind(hold.fingerprint).bind(hold.source_grant_id)
        .bind(hold.base.text()).bind(hold.bonus.text()).bind(hold.expired_offset.text())
        .bind(affiliate.text()).bind(hold.refund_id).fetch_optional(&mut **tx).await?;
    if let Some((matches, wallet_hold_id, inviter_id)) = prior {
        ensure!(matches, "conflicting refund fund reservation");
        return Ok(RefundFunds {
            wallet_hold_id,
            inviter_id,
        });
    }
    let eligible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_payment_orders WHERE id=?1 AND parent=?2 AND order_type='balance' AND effective_status IN ('COMPLETED','PARTIALLY_REFUNDED','REFUND_FAILED'))
        AND NOT EXISTS(SELECT 1 FROM refund_point_holds WHERE refund_id=?3)
        AND NOT EXISTS(SELECT 1 FROM affiliate_refund_reservations WHERE refund_id=?3)
        AND NOT EXISTS(SELECT 1 FROM legacy_payment_refunds WHERE id=?3 OR (order_id=?1 AND status IN ('REQUESTED','RESERVED','SUBMITTING','PENDING')))
        AND NOT EXISTS(SELECT 1 FROM legacy_wallet_holds WHERE reference_id=?3 AND purpose IN ('payment_refund','affiliate_refund'))")
        .bind(hold.order_id).bind(hold.user_id).bind(hold.refund_id).fetch_one(&mut **tx).await?;
    ensure!(
        eligible,
        "refund order or existing fund reservation conflicts"
    );
    let wallet_hold_id = reserve_refund_points(tx, hold).await?;
    let inviter_id = reserve_affiliate_reversal(tx, hold.refund_id, hold.order_id, affiliate)
        .await?
        .map(|r| r.inviter_id);
    sqlx::query("INSERT INTO refund_fund_reservations(refund_id,order_id,user_id,fingerprint,source_grant_id,base_points,bonus_points,expired_offset,affiliate_points,wallet_hold_id,affiliate_refund_id)
        VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .bind(hold.refund_id).bind(hold.order_id).bind(hold.user_id).bind(hold.fingerprint).bind(hold.source_grant_id)
        .bind(hold.base.text()).bind(hold.bonus.text()).bind(hold.expired_offset.text()).bind(affiliate.text())
        .bind(&wallet_hold_id).bind(inviter_id.as_ref().map(|_|hold.refund_id)).execute(&mut **tx).await?;
    Ok(RefundFunds {
        wallet_hold_id,
        inviter_id,
    })
}
