use super::{Amount, Balances};
use anyhow::{Context, Result, ensure};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};

pub struct RefundHold<'a> {
    pub user_id: &'a str,
    pub order_id: &'a str,
    pub refund_id: &'a str,
    pub fingerprint: &'a str,
    pub source_grant_id: Option<&'a str>,
    pub base: Amount,
    pub bonus: Amount,
    pub expired_offset: Amount,
}

/// The refund writer commits the hold and its refund record together.
pub async fn reserve_refund_points(
    tx: &mut Transaction<'_, Sqlite>,
    hold: &RefundHold<'_>,
) -> Result<Option<String>> {
    let mut guard = tx.begin().await?;
    match reserve(&mut guard, hold).await {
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

pub(super) fn money(n: i128) -> Result<String> {
    Ok(Amount::from_units(n)
        .context("refund points exceed wallet range")?
        .text())
}

async fn reserve(db: &mut SqliteConnection, h: &RefundHold<'_>) -> Result<Option<String>> {
    let base = h.base.units();
    let bonus = h.bonus.units() - h.expired_offset.units();
    ensure!(
        base >= 0 && bonus >= 0 && h.expired_offset.units() >= 0,
        "invalid refund point split"
    );
    ensure!(
        !h.refund_id.trim().is_empty() && !h.fingerprint.is_empty(),
        "missing refund identity"
    );
    let prior:Option<(String,bool)>=sqlx::query_as("SELECT id,user_id=? AND order_id=? AND fingerprint=? AND source_grant_id IS ?
        AND recharge_amount=? AND bonus_amount=? AND expired_offset=? FROM refund_point_holds WHERE refund_id=?")
        .bind(h.user_id).bind(h.order_id).bind(h.fingerprint).bind(h.source_grant_id).bind(money(-base)?)
        .bind(money(-bonus)?).bind(h.expired_offset.text()).bind(h.refund_id).fetch_optional(&mut *db).await?;
    if let Some((id, matches)) = prior {
        ensure!(matches, "conflicting refund point reservation");
        return Ok(Some(id));
    }
    if base + bonus == 0 {
        return Ok(None);
    }
    let eligible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_payment_orders WHERE id=? AND parent=? AND order_type='balance' AND effective_status IN ('COMPLETED','PARTIALLY_REFUNDED','REFUND_FAILED'))
        AND NOT EXISTS(SELECT 1 FROM legacy_payment_refunds WHERE id=?) AND NOT EXISTS(SELECT 1 FROM legacy_wallet_holds WHERE reference_id=? AND purpose='payment_refund')")
        .bind(h.order_id).bind(h.user_id).bind(h.refund_id).bind(h.refund_id).fetch_one(&mut *db).await?;
    ensure!(eligible, "refund order or historical reservation conflicts");
    let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(h.user_id)
        .fetch_one(&mut *db)
        .await?;
    let [r, b, fr, fb, _] = wallet.amounts().context("invalid refund wallet balances")?;
    ensure!(
        base <= (r.units() + b.units()).max(0),
        "insufficient available refund points"
    );
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let mut allocated = 0;
    if bonus>0 && let Some(grant)=h.source_grant_id
        && let Some((remaining,frozen))=sqlx::query_as::<_,(String,String)>("SELECT remaining_amount,frozen_amount FROM wallet_bonus_grants WHERE id=? AND user_id=?")
        .bind(grant).bind(h.user_id).fetch_optional(&mut *db).await? {
        let remaining=Amount::canonical(&remaining).context("invalid source reward balance")?.units();
        let frozen=Amount::canonical(&frozen).context("invalid frozen reward balance")?.units();
        ensure!(remaining>=0 && frozen>=0,"invalid source reward allocation");
        allocated=remaining.min(bonus);
        if allocated>0{
            sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount=?,frozen_amount=?,status='held',updated_at_us=? WHERE id=? AND user_id=?")
                .bind(money(remaining-allocated)?).bind(money(frozen+allocated)?).bind(now).bind(grant).bind(h.user_id).execute(&mut *db).await?;
        }
    }
    let after_r = money(r.units() - base)?;
    let after_b = money(b.units() - bonus)?;
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?")
        .bind(&after_r).bind(&after_b).bind(money(fr.units()+base)?).bind(money(fb.units()+bonus)?).bind(h.user_id).execute(&mut *db).await?;
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO refund_point_holds(id,refund_id,order_id,user_id,fingerprint,source_grant_id,allocated_bonus,expired_offset,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us)
        VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(&id).bind(h.refund_id).bind(h.order_id).bind(h.user_id).bind(h.fingerprint).bind(h.source_grant_id)
        .bind(money(allocated)?).bind(h.expired_offset.text()).bind(money(-base-bonus)?).bind(money(-base)?).bind(money(-bonus)?)
        .bind(wallet.recharge_balance).bind(after_r).bind(wallet.bonus_balance).bind(after_b).bind(now).execute(db).await?;
    Ok(Some(id))
}
