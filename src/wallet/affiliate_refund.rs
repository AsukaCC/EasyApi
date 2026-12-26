use super::{Amount, HoldSettlement, refund_hold::money};
use anyhow::{Context, Result, ensure};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};
mod imported;
mod quota;
mod wallet;
pub use imported::settle_imported_affiliate_reversal;
pub(crate) use quota::available_affiliate_quota;

pub struct AffiliateReservation {
    pub inviter_id: String,
    pub wallet_target: Amount,
}

fn units(raw: &str) -> Result<i128> {
    Ok(Amount::canonical(raw)
        .context("invalid affiliate amount")?
        .units())
}

pub async fn reserve_affiliate_reversal(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    amount: Amount,
) -> Result<Option<AffiliateReservation>> {
    let mut guard = tx.begin().await?;
    let result = reserve(&mut guard, refund, order, amount).await;
    match result {
        Ok(reservation) => {
            guard.commit().await?;
            Ok(reservation)
        }
        Err(e) => {
            guard.rollback().await?;
            Err(e)
        }
    }
}

async fn reserve(
    db: &mut SqliteConnection,
    refund: &str,
    order: &str,
    amount: Amount,
) -> Result<Option<AffiliateReservation>> {
    ensure!(
        !refund.is_empty() && !order.is_empty() && amount.units() >= 0,
        "invalid affiliate reservation"
    );
    let existing:Option<(String,String,bool)>=sqlx::query_as("SELECT inviter_id,wallet_target,order_id=? AND amount=? AND released=0 AND reverse_ledger_id IS NULL AND imported=0 FROM affiliate_refund_reservations WHERE refund_id=?")
        .bind(order).bind(amount.text()).bind(refund).fetch_optional(&mut *db).await?;
    if let Some((inviter_id, target, matches)) = existing {
        ensure!(matches, "conflicting affiliate refund reservation");
        return Ok(Some(AffiliateReservation {
            inviter_id,
            wallet_target: Amount::canonical(&target).context("invalid wallet target")?,
        }));
    }
    if amount == Amount::default() {
        return Ok(None);
    }
    let rows = sqlx::query_as::<_, (String, String, String, String, String, bool)>(
        "SELECT id,user_id,amount,reserved_reversal_amount,reversed_amount,frozen_until_us IS NOT NULL
         FROM user_affiliate_ledger WHERE source_order_id=? AND action='accrue' ORDER BY created_us,id",
    )
    .bind(order)
    .fetch_all(&mut *db)
    .await?;
    let inviter = rows.first().context("missing affiliate accrual")?.1.clone();
    let mut remaining = amount.units();
    let mut allocations = Vec::new();
    let mut order_frozen = 0;
    for (id, user, accrued, reserved, reversed, frozen) in rows {
        ensure!(user == inviter, "multiple inviters for order");
        let reserved = units(&reserved)?;
        let available = (units(&accrued)? - reserved - units(&reversed)?).max(0);
        let part = available.min(remaining);
        if part > 0 {
            if frozen {
                order_frozen += part;
            }
            allocations.push((id, part, reserved + part));
            remaining -= part;
        }
    }
    ensure!(
        remaining == 0,
        "affiliate reversal exceeds unreversed accrual"
    );
    let (available, frozen): (String, String) =
        sqlx::query_as("SELECT aff_quota,aff_frozen_quota FROM user_affiliates WHERE user_id=?")
            .bind(&inviter)
            .fetch_one(&mut *db)
            .await?;
    let available = available_affiliate_quota(db, &inviter, &available, None).await?;
    // Already credited orders must not borrow a different order's seven-day
    // freeze: that accrual will still be due in full at its own cutoff.
    let pool = available.units() + units(&frozen)?.clamp(0, order_frozen);
    let wallet_target =
        Amount::from_units((amount.units() - pool).max(0)).context("wallet target out of range")?;
    sqlx::query("INSERT INTO affiliate_refund_reservations(refund_id,order_id,inviter_id,amount,wallet_target) VALUES(?,?,?,?,?)")
        .bind(refund).bind(order).bind(&inviter).bind(amount.text()).bind(wallet_target.text()).execute(&mut *db).await?;
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    for (id, part, new_reserved) in allocations {
        sqlx::query(
            "UPDATE user_affiliate_ledger SET reserved_reversal_amount=?,updated_us=? WHERE id=?",
        )
        .bind(money(new_reserved)?)
        .bind(now)
        .bind(&id)
        .execute(&mut *db)
        .await?;
        sqlx::query(
            "INSERT INTO affiliate_refund_allocations(refund_id,ledger_id,amount) VALUES(?,?,?)",
        )
        .bind(refund)
        .bind(id)
        .bind(money(part)?)
        .execute(&mut *db)
        .await?;
    }
    wallet::hold(db, refund, &inviter, wallet_target, now).await?;
    Ok(Some(AffiliateReservation {
        inviter_id: inviter,
        wallet_target,
    }))
}

pub async fn release_affiliate_reservation(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
) -> Result<()> {
    settle_reservation(tx, refund, order, HoldSettlement::Release)
        .await
        .map(|_| ())
}

pub async fn capture_affiliate_reservation(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
) -> Result<String> {
    settle_reservation(tx, refund, order, HoldSettlement::Capture).await
}

async fn settle_reservation(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    action: HoldSettlement,
) -> Result<String> {
    let mut guard = tx.begin().await?;
    match settle(&mut guard, refund, order, action, None).await {
        Ok(inviter) => {
            guard.commit().await?;
            Ok(inviter)
        }
        Err(e) => {
            guard.rollback().await?;
            Err(e)
        }
    }
}

async fn settle(
    db: &mut SqliteConnection,
    refund: &str,
    order: &str,
    action: HoldSettlement,
    imported_hold: Option<Amount>,
) -> Result<String> {
    let (released,captured,amount,inviter):(bool,bool,String,String)=sqlx::query_as("SELECT released,reverse_ledger_id IS NOT NULL,amount,inviter_id FROM affiliate_refund_reservations WHERE refund_id=? AND order_id=? AND imported=?")
        .bind(refund).bind(order).bind(imported_hold.is_some()).fetch_one(&mut *db).await?;
    let capture = action == HoldSettlement::Capture;
    if released || captured {
        ensure!(
            capture == captured && released != captured,
            "affiliate reservation already settled differently"
        );
        return Ok(inviter);
    }
    let rows = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT l.id,a.amount,l.reserved_reversal_amount,l.reversed_amount
         FROM affiliate_refund_allocations a JOIN user_affiliate_ledger l ON a.ledger_id=l.id
         WHERE a.refund_id=? AND l.source_order_id=? AND l.user_id=? AND l.action='accrue'",
    )
    .bind(refund)
    .bind(order)
    .bind(&inviter)
    .fetch_all(&mut *db)
    .await?;
    let mut remaining = units(&amount)?;
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    for (id, part, reserved, reversed) in rows {
        let part = units(&part)?;
        let reserved = units(&reserved)?;
        ensure!(
            part > 0 && part <= remaining && part <= reserved,
            "invalid affiliate settlement"
        );
        sqlx::query(
            "UPDATE user_affiliate_ledger SET reserved_reversal_amount=?,reversed_amount=?,updated_us=? WHERE id=?",
        )
        .bind(money(reserved - part)?)
        .bind(if capture { money(units(&reversed)? + part)? } else { reversed })
        .bind(now)
        .bind(id)
        .execute(&mut *db)
        .await?;
        remaining -= part;
    }
    ensure!(remaining == 0, "incomplete affiliate settlement");
    let held = match imported_hold {
        Some(amount) => amount.units(),
        None => wallet::settle_hold(db, refund, &inviter, action, now).await?,
    };
    if capture {
        let pool_target = units(&amount)? - held;
        ensure!(pool_target >= 0, "affiliate hold exceeds reversal");
        let (available, frozen): (String, String) = sqlx::query_as(
            "SELECT aff_quota,aff_frozen_quota FROM user_affiliates WHERE user_id=?",
        )
        .bind(&inviter)
        .fetch_one(&mut *db)
        .await?;
        let frozen = units(&frozen)?.max(0);
        let available = units(&available)?.max(0);
        let from_frozen = if pool_target > 0 && frozen > 0 {
            pool_target.min(quota::unallocated_frozen(db, &inviter, frozen).await?)
        } else {
            0
        };
        let from_available = (pool_target - from_frozen).min(available);
        sqlx::query("UPDATE user_affiliates SET aff_quota=?,aff_frozen_quota=?,updated_us=? WHERE user_id=?")
            .bind(money(available-from_available)?).bind(money(frozen-from_frozen)?).bind(now).bind(&inviter).execute(&mut *db).await?;
        wallet::debit(
            db,
            refund,
            &inviter,
            pool_target - from_frozen - from_available,
            now,
        )
        .await?;
        let ledger = uuid::Uuid::now_v7().to_string();
        let result = sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,source_order_id,created_us,updated_us) SELECT ?,?,'reverse',?,parent,id,?,? FROM payment_history_records WHERE kind='order' AND id=?")
            .bind(&ledger).bind(&inviter).bind(&amount).bind(now).bind(now).bind(order).execute(&mut *db).await?;
        ensure!(
            result.rows_affected() == 1,
            "missing affiliate source order"
        );
        sqlx::query(
            "UPDATE affiliate_refund_reservations SET reverse_ledger_id=? WHERE refund_id=?",
        )
        .bind(ledger)
        .bind(refund)
        .execute(db)
        .await?;
    } else {
        sqlx::query("UPDATE affiliate_refund_reservations SET released=1 WHERE refund_id=?")
            .bind(refund)
            .execute(db)
            .await?;
    }
    Ok(inviter)
}
