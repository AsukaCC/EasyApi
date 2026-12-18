use super::{Amount, Balances, HoldSettlement, refund_hold::money};
use anyhow::{Context, Result, ensure};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};

#[derive(sqlx::FromRow)]
struct Hold {
    user_id: String,
    source_grant_id: Option<String>,
    allocated_bonus: String,
    amount: String,
    recharge_amount: String,
    bonus_amount: String,
    action: Option<String>,
}

fn units(raw: &str) -> Result<i128> {
    Ok(Amount::canonical(raw)
        .context("invalid stored refund points")?
        .units())
}

pub async fn settle_refund_points(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    hold: &str,
    action: HoldSettlement,
) -> Result<()> {
    let mut guard = tx.begin().await?;
    match settle(&mut guard, refund, hold, action).await {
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

async fn settle(
    db: &mut SqliteConnection,
    refund: &str,
    id: &str,
    action: HoldSettlement,
) -> Result<()> {
    let hold:Hold=sqlx::query_as("SELECT h.user_id,h.source_grant_id,h.allocated_bonus,h.amount,h.recharge_amount,h.bonus_amount,s.action
        FROM refund_point_holds h LEFT JOIN refund_point_settlements s ON s.hold_id=h.id WHERE h.id=? AND h.refund_id=?")
        .bind(id).bind(refund).fetch_optional(&mut *db).await?.context("refund hold not found")?;
    if let Some(prior) = hold.action {
        ensure!(
            prior == action.action(),
            "refund hold already settled differently"
        );
        return Ok(());
    }
    let base = -units(&hold.recharge_amount)?;
    let bonus = -units(&hold.bonus_amount)?;
    let allocated = units(&hold.allocated_bonus)?;
    let total = -units(&hold.amount)?;
    ensure!(
        base >= 0 && (0..=bonus).contains(&allocated) && total > 0 && total == base + bonus,
        "invalid refund hold split"
    );
    let mut allocations = Vec::new();
    if allocated > 0 {
        allocations.push((
            hold.source_grant_id.context("missing source grant")?,
            allocated,
        ));
    }
    apply(
        db,
        Settlement {
            user: &hold.user_id,
            hold: id,
            base,
            bonus,
            allocations,
            imported: false,
        },
        action,
    )
    .await
}

struct Settlement<'a> {
    user: &'a str,
    hold: &'a str,
    base: i128,
    bonus: i128,
    allocations: Vec<(String, i128)>,
    imported: bool,
}

async fn apply(
    db: &mut SqliteConnection,
    entry: Settlement<'_>,
    action: HoldSettlement,
) -> Result<()> {
    let Settlement {
        user,
        hold: id,
        base,
        bonus,
        allocations,
        imported,
    } = entry;
    let total = base + bonus;
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(user)
        .fetch_one(&mut *db)
        .await?;
    let [r, b, fr, fb, _] = wallet.amounts().context("invalid wallet balances")?;
    ensure!(
        fr.units() >= base && fb.units() >= bonus,
        "insufficient frozen refund points"
    );
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    for (grant, allocated) in allocations {
        let (left,held,reversed,status):(String,String,String,String)=sqlx::query_as("SELECT remaining_amount,frozen_amount,reversed_amount,status FROM wallet_bonus_grants WHERE id=? AND user_id=?").bind(&grant).bind(user).fetch_one(&mut *db).await?;
        let held = units(&held)? - allocated;
        let mut left = units(&left)?;
        let mut reversed = units(&reversed)?;
        ensure!(
            held >= 0 && left >= 0 && reversed >= 0,
            "invalid refund grant balances"
        );
        let status = match action {
            HoldSettlement::Release => {
                left += allocated;
                if held > 0 { "held" } else { "active" }
            }
            HoldSettlement::Capture => {
                reversed += allocated;
                if held == 0 && left == 0 {
                    "reversed"
                } else {
                    status.as_str()
                }
            }
        };
        sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount=?,frozen_amount=?,reversed_amount=?,status=?,updated_at_us=? WHERE id=? AND user_id=?")
            .bind(money(left)?).bind(money(held)?).bind(money(reversed)?).bind(status).bind(now).bind(grant).bind(user).execute(&mut *db).await?;
    }
    let release = action == HoldSettlement::Release;
    let recharge_after = money(r.units() + if release { base } else { 0 })?;
    let bonus_after = money(b.units() + if release { bonus } else { 0 })?;
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?")
        .bind(&recharge_after).bind(&bonus_after).bind(money(fr.units()-base)?).bind(money(fb.units()-bonus)?).bind(user).execute(&mut *db).await?;
    let sign = if release { 1 } else { -1 };
    let table = if imported {
        "imported_refund_settlements"
    } else {
        "refund_point_settlements"
    };
    sqlx::query(&format!("INSERT INTO {table}(id,hold_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us)
        VALUES(?,?,?,?,?,?,?,?,?,?,?)")).bind(uuid::Uuid::now_v7().to_string()).bind(id).bind(action.action()).bind(money(sign*total)?).bind(money(sign*base)?).bind(money(sign*bonus)?)
        .bind(wallet.recharge_balance).bind(recharge_after).bind(wallet.bonus_balance).bind(bonus_after).bind(now).execute(db).await?;
    Ok(())
}

pub async fn settle_imported_refund_points(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    user: &str,
    action: HoldSettlement,
) -> Result<()> {
    let mut guard = tx.begin().await?;
    match imported(&mut guard, refund, order, user, action).await {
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

async fn imported(
    db: &mut SqliteConnection,
    refund: &str,
    order: &str,
    user: &str,
    action: HoldSettlement,
) -> Result<()> {
    #[derive(sqlx::FromRow)]
    struct Imported {
        id: String,
        amount: String,
        recharge_amount: String,
        bonus_amount: String,
        base_points: String,
        bonus_points: String,
        bonus_expired_offset: String,
        refund_status: String,
        prior: Option<String>,
    }
    let h=sqlx::query_as::<_,Imported>("SELECT h.id,h.amount,h.recharge_amount,h.bonus_amount,r.base_points,r.bonus_points,r.bonus_expired_offset,r.status refund_status,s.action prior
        FROM legacy_payment_refunds r JOIN legacy_wallet_holds h ON h.id=r.wallet_hold_id AND h.user_id=r.user_id AND h.purpose='payment_refund' AND h.reference_id=r.id
        JOIN payment_history_records o ON o.kind='order' AND o.id=r.order_id AND o.parent=r.user_id
        LEFT JOIN imported_refund_settlements s ON s.hold_id=h.id WHERE r.id=? AND r.order_id=? AND r.user_id=? AND h.status='held'
        AND h.refunded_amount='0.00000000' AND h.refunded_bonus_amount='0.00000000' AND h.refunded_recharge_amount='0.00000000'")
        .bind(refund).bind(order).bind(user).fetch_one(&mut *db).await?;
    if let Some(prior) = h.prior {
        ensure!(
            prior == action.action(),
            "imported hold already settled differently"
        );
        return Ok(());
    }
    ensure!(
        matches!(
            h.refund_status.as_str(),
            "RESERVED" | "SUBMITTING" | "PENDING"
        ),
        "imported refund state conflict"
    );
    let base = units(&h.recharge_amount)?;
    let bonus = units(&h.bonus_amount)?;
    let offset = units(&h.bonus_expired_offset)?;
    ensure!(
        base >= 0
            && bonus >= 0
            && offset >= 0
            && base + bonus > 0
            && units(&h.amount)? == base + bonus
            && units(&h.base_points)? == base
            && units(&h.bonus_points)? == bonus + offset,
        "imported refund amounts conflict"
    );
    finish_imported(db, &h.id, user, base, bonus, false, action).await
}

async fn finish_imported(
    db: &mut SqliteConnection,
    id: &str,
    user: &str,
    base: i128,
    bonus: i128,
    fully_allocated: bool,
    action: HoldSettlement,
) -> Result<()> {
    let opening: bool =
        sqlx::query_scalar("SELECT matches_opening FROM legacy_hold_openings WHERE user_id=?")
            .bind(user)
            .fetch_one(&mut *db)
            .await?;
    ensure!(opening, "imported hold opening mismatch");
    let rows:Vec<(String,String,String,bool)>=sqlx::query_as("SELECT a.bonus_grant_id,a.amount,a.refunded_amount,EXISTS(SELECT 1 FROM legacy_hold_grant_differences d WHERE d.grant_id=a.bonus_grant_id) FROM legacy_hold_allocations a WHERE a.hold_id=? ORDER BY a.bonus_grant_id")
        .bind(id).fetch_all(&mut *db).await?;
    let mut left = bonus;
    let mut allocations = Vec::with_capacity(rows.len());
    for (grant, n, refunded, diff) in rows {
        let n = units(&n)?;
        ensure!(
            !diff && units(&refunded)? == 0 && n > 0 && n <= left,
            "invalid imported refund allocation"
        );
        left -= n;
        allocations.push((grant, n));
    }
    ensure!(
        !fully_allocated || left == 0,
        "incomplete imported affiliate wallet allocation"
    );
    apply(
        db,
        Settlement {
            user,
            hold: id,
            base,
            bonus,
            allocations,
            imported: true,
        },
        action,
    )
    .await
}

/// Returns the actual inviter wallet reservation, including zero when no wallet hold was needed.
pub async fn settle_imported_affiliate_hold(
    tx: &mut Transaction<'_, Sqlite>,
    refund: &str,
    order: &str,
    owner: &str,
    inviter: &str,
    action: HoldSettlement,
) -> Result<Amount> {
    let mut guard = tx.begin().await?;
    match imported_affiliate(&mut guard, refund, order, owner, inviter, action).await {
        Ok(amount) => {
            guard.commit().await?;
            Ok(amount)
        }
        Err(error) => {
            guard.rollback().await?;
            Err(error)
        }
    }
}

async fn imported_affiliate(
    db: &mut SqliteConnection,
    refund: &str,
    order: &str,
    owner: &str,
    inviter: &str,
    action: HoldSettlement,
) -> Result<Amount> {
    let (target,status):(String,String)=sqlx::query_as("SELECT r.affiliate_rebate_points,r.status FROM legacy_payment_refunds r
        JOIN payment_history_records o ON o.kind='order' AND o.id=r.order_id AND o.parent=r.user_id
        WHERE r.id=?1 AND r.order_id=?2 AND r.user_id=?3
        AND EXISTS(SELECT 1 FROM user_affiliate_ledger WHERE source_order_id=?2 AND action='accrue' AND user_id=?4)
        AND NOT EXISTS(SELECT 1 FROM user_affiliate_ledger WHERE source_order_id=?2 AND action='accrue' AND (user_id<>?4 OR (source_user_id IS NOT NULL AND source_user_id<>?3)))")
        .bind(refund).bind(order).bind(owner).bind(inviter).fetch_one(&mut *db).await?;
    let target = units(&target)?;
    ensure!(target > 0, "missing imported affiliate amount");
    #[derive(sqlx::FromRow)]
    struct WalletHold {
        id: String,
        user_id: String,
        amount: String,
        recharge_amount: String,
        bonus_amount: String,
        eligible: bool,
        prior: Option<String>,
    }
    let hold=sqlx::query_as::<_,WalletHold>("SELECT h.id,h.user_id,h.amount,h.recharge_amount,h.bonus_amount,
        (h.status='held' AND h.refunded_amount='0.00000000' AND h.refunded_recharge_amount='0.00000000' AND h.refunded_bonus_amount='0.00000000') eligible,s.action prior
        FROM legacy_wallet_holds h LEFT JOIN imported_refund_settlements s ON s.hold_id=h.id
        WHERE h.purpose='affiliate_refund' AND h.reference_id=?").bind(refund).fetch_optional(&mut *db).await?;
    let active = matches!(status.as_str(), "RESERVED" | "SUBMITTING" | "PENDING");
    let Some(h) = hold else {
        ensure!(active, "imported refund state conflict");
        return Ok(Amount::default());
    };
    let amount = Amount::canonical(&h.amount).context("invalid imported affiliate amount")?;
    let base = units(&h.recharge_amount)?;
    let bonus = units(&h.bonus_amount)?;
    ensure!(
        h.user_id == inviter
            && h.eligible
            && base >= 0
            && bonus >= 0
            && amount.units() == base + bonus
            && (1..=target).contains(&amount.units()),
        "imported affiliate hold conflict"
    );
    if let Some(prior) = h.prior {
        ensure!(
            prior == action.action(),
            "imported affiliate hold already settled differently"
        );
    } else {
        ensure!(active, "imported refund state conflict");
        finish_imported(db, &h.id, inviter, base, bonus, true, action).await?;
    }
    Ok(amount)
}
