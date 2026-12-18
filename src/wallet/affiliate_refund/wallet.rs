use super::{Amount, Context, Result, SqliteConnection, ensure, money, units};
use crate::wallet::{
    Balances, HoldSettlement, consume_grants,
    debit::{GrantHold, allocate_grants},
};

pub(super) async fn hold(
    db: &mut SqliteConnection,
    refund: &str,
    user: &str,
    target: Amount,
    now: i64,
) -> Result<()> {
    if target == Amount::default() {
        return Ok(());
    }
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(user)
        .fetch_one(&mut *db)
        .await?;
    let [r, b, _, _, _] = wallet.amounts().context("invalid inviter balances")?;
    let take = target.units().min((r.units() + b.units()).max(0));
    if take == 0 {
        return Ok(());
    }
    let cap = Amount::from_units(take.min(b.units().max(0))).context("invalid inviter bonus")?;
    let bonus = allocate_grants(db, user, cap, now, Some(GrantHold::AffiliateRefund(refund)))
        .await?
        .units();
    record(
        db,
        &wallet,
        Movement {
            refund,
            user,
            action: Action::Hold,
            base: bonus - take,
            bonus: -bonus,
            now,
        },
    )
    .await
}

pub(super) async fn settle_hold(
    db: &mut SqliteConnection,
    refund: &str,
    user: &str,
    action: HoldSettlement,
    now: i64,
) -> Result<i128> {
    let Some((r,b))=sqlx::query_as::<_,(String,String)>("SELECT recharge_amount,bonus_amount FROM affiliate_refund_wallet_events WHERE refund_id=? AND action='hold'").bind(refund).fetch_optional(&mut *db).await? else{return Ok(0);};
    let base = -units(&r)?;
    let bonus = -units(&b)?;
    ensure!(
        base >= 0 && bonus >= 0 && base + bonus > 0,
        "invalid inviter hold"
    );
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(user)
        .fetch_one(&mut *db)
        .await?;
    let allocations:Vec<(String,String,String,String,String,String)>=sqlx::query_as("SELECT g.id,a.amount,g.remaining_amount,g.frozen_amount,g.reversed_amount,g.status FROM affiliate_refund_wallet_allocations a JOIN wallet_bonus_grants g ON g.id=a.grant_id WHERE a.refund_id=? AND g.user_id=?")
        .bind(refund).bind(user).fetch_all(&mut *db).await?;
    let mut left = bonus;
    for (grant, amount, remaining, frozen, reversed, status) in allocations {
        let amount = units(&amount)?;
        let frozen = units(&frozen)? - amount;
        ensure!(
            amount > 0 && amount <= left && frozen >= 0,
            "invalid inviter grant allocation"
        );
        left -= amount;
        let mut remaining = units(&remaining)?;
        let mut reversed = units(&reversed)?;
        let status = match action {
            HoldSettlement::Release => {
                remaining += amount;
                if frozen > 0 { "held" } else { "active" }
            }
            HoldSettlement::Capture => {
                reversed += amount;
                if remaining == 0 && frozen == 0 {
                    "reversed"
                } else {
                    &status
                }
            }
        };
        sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount=?,frozen_amount=?,reversed_amount=?,status=?,updated_at_us=? WHERE id=? AND user_id=?")
            .bind(money(remaining)?).bind(money(frozen)?).bind(money(reversed)?).bind(status).bind(now).bind(grant).bind(user).execute(&mut *db).await?;
    }
    ensure!(left == 0, "missing inviter hold allocations");
    let (action, sign) = match action {
        HoldSettlement::Release => (Action::Release, 1),
        HoldSettlement::Capture => (Action::Capture, -1),
    };
    record(
        db,
        &wallet,
        Movement {
            refund,
            user,
            action,
            base: sign * base,
            bonus: sign * bonus,
            now,
        },
    )
    .await?;
    Ok(base + bonus)
}

pub(super) async fn debit(
    db: &mut SqliteConnection,
    refund: &str,
    user: &str,
    amount: i128,
    now: i64,
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(user)
        .fetch_one(&mut *db)
        .await?;
    let [_, b, _, _, _] = wallet.amounts().context("invalid inviter balances")?;
    let cap = Amount::from_units(amount.min(b.units().max(0))).context("invalid inviter debit")?;
    let bonus = consume_grants(db, user, cap, now).await?.units();
    record(
        db,
        &wallet,
        Movement {
            refund,
            user,
            action: Action::Debit,
            base: bonus - amount,
            bonus: -bonus,
            now,
        },
    )
    .await
}

enum Action {
    Hold,
    Capture,
    Release,
    Debit,
}

struct Movement<'a> {
    refund: &'a str,
    user: &'a str,
    action: Action,
    base: i128,
    bonus: i128,
    now: i64,
}

async fn record(db: &mut SqliteConnection, wallet: &Balances, m: Movement<'_>) -> Result<()> {
    let [r, b, fr, fb, _] = wallet.amounts().context("invalid inviter balances")?;
    // Event amounts are signed; capturing a hold affects frozen buckets only.
    let (action, available_delta, frozen_delta) = match m.action {
        Action::Hold => ("hold", 1, -1),
        Action::Release => ("release", 1, -1),
        Action::Capture => ("capture", 0, 1),
        Action::Debit => ("debit", 1, 0),
    };
    let recharge_after = money(r.units() + available_delta * m.base)?;
    let bonus_after = money(b.units() + available_delta * m.bonus)?;
    let frozen_r = fr.units() + frozen_delta * m.base;
    let frozen_b = fb.units() + frozen_delta * m.bonus;
    ensure!(
        frozen_r >= 0 && frozen_b >= 0,
        "insufficient frozen inviter balance"
    );
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?")
        .bind(&recharge_after).bind(&bonus_after).bind(money(frozen_r)?).bind(money(frozen_b)?).bind(m.user).execute(&mut *db).await?;
    sqlx::query("INSERT INTO affiliate_refund_wallet_events(id,refund_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(m.refund).bind(action).bind(money(m.base+m.bonus)?).bind(money(m.base)?).bind(money(m.bonus)?)
        .bind(&wallet.recharge_balance).bind(recharge_after).bind(&wallet.bonus_balance).bind(bonus_after).bind(m.now).execute(db).await?;
    Ok(())
}
