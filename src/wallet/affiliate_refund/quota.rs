use super::{Amount, Context, Result, SqliteConnection, units};
use futures_util::TryStreamExt;

/// The admin overview can project a cutoff without thawing anything. Writers
/// already moved every eligible accrual into the quota within their transaction.
pub(crate) async fn available_affiliate_quota(
    db: &mut SqliteConnection,
    user: &str,
    quota: &str,
    cutoff: Option<i64>,
) -> Result<Amount> {
    let mut available = units(quota)?;
    if cutoff.is_none() && available <= 0 {
        return Ok(Amount::default());
    }
    let mut reserved = 0_i128;
    let mut rows = sqlx::query_as::<_, (bool, String, String, String)>(
        "SELECT frozen_until_us IS NOT NULL,amount,reversed_amount,reserved_reversal_amount
         FROM user_affiliate_ledger WHERE user_id=?1 AND action='accrue' AND
         (frozen_until_us<=?2 OR (frozen_until_us IS NULL AND reserved_reversal_amount<>'0.00000000'))",
    )
    .bind(user)
    .bind(cutoff)
    .fetch(&mut *db);
    while let Some((due, gross, reversed, hold)) = rows.try_next().await? {
        if due {
            available = available
                .checked_add((units(&gross)? - units(&reversed)?).max(0))
                .context("affiliate quota overflow")?;
        }
        reserved = reserved
            .checked_add(units(&hold)?.max(0))
            .context("affiliate reservation overflow")?;
    }
    drop(rows);
    if reserved > 0 {
        // A refund of previously credited points may already be secured by a
        // wallet hold. Do not reserve a second time against an unrelated rebate.
        let mut held = sqlx::query_scalar::<_, String>(
            "SELECT e.amount FROM affiliate_refund_reservations r
             JOIN affiliate_refund_wallet_events e USING(refund_id)
             WHERE r.inviter_id=?1 AND r.released=0 AND r.reverse_ledger_id IS NULL AND e.action='hold'
             AND EXISTS (SELECT 1 FROM affiliate_refund_allocations a
                JOIN user_affiliate_ledger l ON l.id=a.ledger_id
                WHERE a.refund_id=r.refund_id AND (l.frozen_until_us IS NULL OR l.frozen_until_us<=?2))",
        )
        .bind(user)
        .bind(cutoff)
        .fetch(db);
        while let Some(raw) = held.try_next().await? {
            reserved = (reserved + units(&raw)?.min(0)).max(0);
        }
    }
    Amount::from_units((available.max(0) - reserved).max(0)).context("affiliate quota out of range")
}

/// Called after recording the reversal. Only the reversed part of this order
/// and legacy frozen balances without a corresponding accrual can be consumed.
pub(super) async fn unallocated_frozen(
    db: &mut SqliteConnection,
    user: &str,
    mut frozen: i128,
) -> Result<i128> {
    let mut rows = sqlx::query_as::<_, (String, String)>(
        "SELECT amount,reversed_amount FROM user_affiliate_ledger
         WHERE user_id=? AND action='accrue' AND frozen_until_us IS NOT NULL",
    )
    .bind(user)
    .fetch(db);
    while let Some((gross, reversed)) = rows.try_next().await? {
        frozen -= (units(&gross)? - units(&reversed)?).max(0);
        if frozen <= 0 {
            return Ok(0);
        }
    }
    Ok(frozen)
}
