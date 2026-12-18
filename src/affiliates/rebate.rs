use super::{detail, policy};
use crate::{user_directory::Error, wallet::Amount};
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;
use uuid::Uuid;

pub(crate) async fn accrue(
    db: &mut SqliteConnection,
    owner: &str,
    order: Option<&str>,
    credited: Amount,
    now: i64,
) -> Result<Amount, Error> {
    let invitee = detail::ensure_profile(db, owner, now)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let Some(inviter_id) = invitee.inviter_id else {
        return Ok(Amount::default());
    };
    let inviter = detail::ensure_profile(db, &inviter_id, now)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    let policy = policy::read(db).await?;
    if policy.days > 0
        && now
            > invitee
                .created_us
                .saturating_add(policy.days * 86_400_000_000)
    {
        return Ok(Amount::default());
    }
    let rate = inviter
        .aff_rebate_rate_percent
        .as_deref()
        .and_then(|s| s.trim().parse().ok())
        .and_then(|v| policy::fixed(&v, true))
        .unwrap_or(policy.rate)
        .units();
    // Both inputs use 8 fractional digits. Divide by the rate scale and by 100.
    let divisor = 10_000_000_000_i128;
    let mut rebate = Amount::from_units((credited.units() * rate + divisor / 2) / divisor)
        .ok_or(Error::OrderUnavailable)?;
    if policy.cap > Amount::default() {
        let mut remaining = policy.cap.units();
        let mut rows=sqlx::query_as::<_,(String,String)>("SELECT amount,reversed_amount FROM user_affiliate_ledger WHERE user_id=? AND source_user_id=? AND action='accrue'")
            .bind(&inviter_id).bind(owner).fetch(&mut *db);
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
    if rebate == Amount::default() {
        return Ok(rebate);
    }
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
        .checked_add(168 * 3_600_000_000)
        .ok_or(Error::OrderUnavailable)?;
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,source_order_id,frozen_until_us,created_us,updated_us)
        VALUES(?1,?2,'accrue',?3,?4,?5,?6,?7,?7)")
        .bind(Uuid::now_v7().to_string()).bind(inviter_id).bind(rebate.text()).bind(owner).bind(order).bind(until).bind(now).execute(db).await?;
    Ok(rebate)
}
