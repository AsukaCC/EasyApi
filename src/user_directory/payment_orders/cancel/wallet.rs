use super::*;
use crate::wallet::{Amount, Balances};

fn conflict() -> Error {
    Error::OrderArchiveConflict("WALLET_HOLD_CONFLICT", "wallet hold cannot be reconciled")
}
fn amount(v: &str) -> Result<Amount> {
    Amount::canonical(v).ok_or_else(conflict)
}
fn add(mut a: Amount, b: Amount) -> Result<Amount> {
    a.add(b).ok_or_else(conflict)?;
    amount(&a.text())
}
fn sub(a: Amount, b: Amount) -> Result<Amount> {
    a.stored_sub(b)
        .filter(|n| *n >= Amount::default())
        .ok_or_else(conflict)
}

pub(super) async fn release(
    db: &mut SqliteConnection,
    doc: &Value,
    owner: &str,
    hold: &str,
    source: &str,
    us: i64,
    reason: &str,
) -> Result<()> {
    let order = doc["id"].as_str().ok_or_else(conflict)?;
    let row:Option<(String,String,String,String)>=sqlx::query_as("SELECT c.status,c.amount,c.recharge_amount,c.bonus_amount FROM current_order_wallet_holds c JOIN legacy_wallet_holds h USING(id)
        WHERE c.id=? AND c.user_id=? AND c.reference_id=? AND c.purpose='subscription_order'
        AND h.refunded_amount='0.00000000' AND h.refunded_recharge_amount='0.00000000' AND h.refunded_bonus_amount='0.00000000' ").bind(hold).bind(owner).bind(order).fetch_optional(&mut *db).await?;
    let (status, total, r, b) = row.ok_or_else(conflict)?;
    for (key, bucket) in [
        ("wallet_amount", &total),
        ("wallet_recharge_amount", &r),
        ("wallet_bonus_amount", &b),
    ] {
        if let Some(value) = doc.get(key).filter(|v| !v.is_null()) {
            let expected = value
                .as_number()
                .map(|n| n.as_str())
                .or_else(|| value.as_str())
                .and_then(Amount::from_decimal_text)
                .ok_or_else(conflict)?;
            if expected != amount(bucket)? {
                return Err(conflict());
            }
        }
    }
    if status == "released" {
        return Ok(());
    }
    if status != "held" {
        return Err(conflict());
    }
    let proven:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_hold_manifest JOIN legacy_grant_manifest USING(singleton,source_id) JOIN legacy_wallet_history_manifest USING(singleton,source_id) JOIN legacy_point_manifest USING(singleton,source_id) WHERE source_id=?) AND EXISTS(SELECT 1 FROM legacy_hold_openings WHERE user_id=? AND matches_opening) AND EXISTS(SELECT 1 FROM legacy_grant_openings WHERE user_id=? AND matches_opening)").bind(source).bind(owner).bind(owner).fetch_one(&mut *db).await?;
    if !proven {
        return Err(unavailable());
    }
    let (total, r, b) = (amount(&total)?, amount(&r)?, amount(&b)?);
    let zero = Amount::default();
    if r < zero || b < zero || total <= zero || add(r, b)? != total {
        return Err(conflict());
    }
    let balances: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
        .bind(owner)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(conflict)?;
    let [rb, bb, fr, fb, _] = balances.amounts().ok_or_else(conflict)?;
    let (ra, ba, fr, fb) = (add(rb, r)?, add(bb, b)?, sub(fr, r)?, sub(fb, b)?);
    let mut restored = zero;
    let allocations:Vec<(String,String,String,String,bool,String,String)>=sqlx::query_as("SELECT g.id,a.amount,g.remaining_amount,g.frozen_amount, EXISTS(SELECT 1 FROM legacy_hold_grant_differences d WHERE d.grant_id=g.id),g.user_id,a.refunded_amount FROM legacy_hold_allocations a JOIN wallet_bonus_grants g ON g.id=a.bonus_grant_id WHERE a.hold_id=?").bind(hold).fetch_all(&mut *db).await?;
    for (gid, n, remaining, frozen, anomaly, grant_owner, refunded) in allocations {
        let n = amount(&n)?;
        if anomaly || owner != grant_owner || amount(&refunded)? != zero || n <= zero {
            return Err(conflict());
        }
        let (remaining, frozen) = (add(amount(&remaining)?, n)?, sub(amount(&frozen)?, n)?);
        restored = add(restored, n)?;
        sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount=?,frozen_amount=?,status=?,updated_at_us=? WHERE id=?").bind(remaining.text()).bind(frozen.text()).bind(if frozen>zero {"held"}else{"active"}).bind(us).bind(gid).execute(&mut *db).await?;
    }
    if restored != b {
        return Err(conflict());
    }
    sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?").bind(ra.text()).bind(ba.text()).bind(fr.text()).bind(fb.text()).bind(owner).execute(&mut *db).await?;
    let stamp = chrono::DateTime::from_timestamp_micros(us).ok_or_else(conflict)?;
    sqlx::query("UPDATE users SET updated_at=? WHERE id=?")
        .bind(stamp.to_rfc3339())
        .bind(owner)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO order_wallet_releases(id,order_id,hold_id,user_id,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us,reason) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(uuid::Uuid::now_v7().to_string()).bind(order).bind(hold).bind(owner).bind(total.text()).bind(r.text()).bind(b.text()).bind(rb.text()).bind(ra.text()).bind(bb.text()).bind(ba.text()).bind(us).bind(reason).execute(db).await?;
    Ok(())
}
