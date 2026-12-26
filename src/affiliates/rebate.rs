use super::{detail, policy};
use crate::{user_directory::Error, wallet::Amount};
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;
use uuid::Uuid;

/// A local recharge may be confirmed while a migrated site's invitation
/// ledger is still being reconciled. Defer it until all sources agree.
pub(crate) async fn source_ready(db: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS(
            SELECT 1 FROM installation i WHERE i.singleton=1 AND i.native_dispatch=0
            AND NOT EXISTS (SELECT 1 FROM certified_affiliate_rebate_import)
        )",
    )
    .fetch_one(db)
    .await
}

pub(crate) enum Source<'a> {
    Order(&'a str),
    AdminEvent(String),
}

pub(crate) async fn accrue(
    db: &mut SqliteConnection,
    owner: &str,
    source: Source<'_>,
    credited: Amount,
    now: i64,
) -> Result<Amount, Error> {
    // A recharge never creates an invitation. Ignore orphaned and archived referrers.
    let inviter_id: Option<String> = sqlx::query_scalar(
        "SELECT a.inviter_id FROM user_affiliates a
         JOIN users u ON u.id=a.inviter_id AND u.deleted_at IS NULL
         WHERE a.user_id=? AND a.inviter_id<>a.user_id",
    )
    .bind(owner)
    .fetch_optional(&mut *db)
    .await?;
    let Some(inviter_id) = inviter_id else {
        return Ok(Amount::default());
    };
    let inviter = detail::ensure_profile(db, &inviter_id, now)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let policy = policy::read(db).await?;
    let rate = policy
        .effective_rate(inviter.aff_rebate_rate_percent.as_deref())
        .units();
    // Both inputs use 8 fractional digits. Divide by the rate scale and by 100.
    let divisor = 10_000_000_000_i128;
    let mut rebate = Amount::from_units((credited.units() * rate + divisor / 2) / divisor)
        .ok_or(Error::OrderUnavailable)?;
    if rebate == Amount::default() || !policy.configured(db).await? {
        return Ok(Amount::default());
    }
    if policy.cap > Amount::default() {
        // The limit follows the invitee, even after an administrator changes the
        // inviter. Legacy accruals paid to the invitee are not inviter rebates.
        let mut remaining = policy.cap.units();
        let mut rows = sqlx::query_as::<_, (String, String)>(
            "SELECT amount,reversed_amount FROM user_affiliate_ledger
             WHERE source_user_id=? AND user_id<>source_user_id AND action='accrue'",
        )
        .bind(owner)
        .fetch(&mut *db);
        while let Some((amount, reversed)) = rows.try_next().await? {
            let amount = Amount::canonical(&amount).ok_or(Error::OrderUnavailable)?;
            let reversed = Amount::canonical(&reversed).ok_or(Error::OrderUnavailable)?;
            remaining -= (amount.units() - reversed.units()).max(0);
            if remaining <= 0 {
                return Ok(Amount::default());
            }
        }
        rebate =
            Amount::from_units(rebate.units().min(remaining)).ok_or(Error::OrderUnavailable)?;
    }
    // A manual recharge has no payment order. Share the principal event's UUID
    // with its one accrual so the records page can reconcile them without guessing
    // by timestamp, exposing private notes or synthesizing a payment order.
    let (ledger_id, order) = match source {
        Source::Order(order) => (Uuid::now_v7().to_string(), Some(order)),
        Source::AdminEvent(id) => {
            if !source_ready(db).await? {
                return Err(Error::WalletPolicyUnavailable);
            }
            (id, None)
        }
    };
    let credited_total = |raw: &str| {
        Amount::canonical(raw)
            .and_then(|value| Amount::from_units(value.units() + rebate.units()))
            .ok_or(Error::OrderUnavailable)
    };
    let frozen = credited_total(&inviter.aff_frozen_quota)?;
    let history = credited_total(&inviter.aff_history_quota)?;
    sqlx::query("UPDATE user_affiliates SET aff_frozen_quota=?,aff_history_quota=?,updated_us=? WHERE user_id=?")
        .bind(frozen.text()).bind(history.text()).bind(now).bind(&inviter_id).execute(&mut *db).await?;
    let until = now
        .checked_add(policy::FREEZE_HOURS * 3_600_000_000)
        .ok_or(Error::OrderUnavailable)?;
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,source_order_id,frozen_until_us,created_us,updated_us)
        VALUES(?1,?2,'accrue',?3,?4,?5,?6,?7,?7)")
        .bind(ledger_id).bind(inviter_id).bind(rebate.text()).bind(owner).bind(order).bind(until).bind(now).execute(db).await?;
    Ok(rebate)
}
