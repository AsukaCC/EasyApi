use super::{Amount, Error, Store};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(in crate::auth) async fn redeem(store: &Store, owner: &str, code: &str) -> Result<(), Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let disabled:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='promo_code_enabled' AND value='false')").fetch_one(&mut *tx).await?;
    if disabled {
        return Ok(());
    }
    let Ok(promo) = super::usable(&mut tx, code).await? else {
        return Ok(());
    };
    let digest = Sha256::digest(format!("wallet-promo:{}:{owner}", promo.id));
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM promo_code_usages WHERE promo_code_id=?1 AND user_id=?2)
        OR EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE digest=?3)
        OR EXISTS(SELECT 1 FROM promo_wallet_credits WHERE digest=?3)",
    )
    .bind(&promo.id)
    .bind(owner)
    .bind(&digest[..])
    .fetch_one(&mut *tx)
    .await?;
    if used {
        return Ok(());
    }
    let amount = Amount::from_decimal_text(&promo.bonus_amount)
        .filter(|v| *v > Amount::default())
        .ok_or(Error::Unavailable)?;
    let (recharge, before): (String, String) = sqlx::query_as(
        "SELECT recharge_balance,bonus_balance FROM wallet_balances WHERE user_id=?",
    )
    .bind(owner)
    .fetch_one(&mut *tx)
    .await?;
    let mut after = Amount::canonical(&before).ok_or(Error::Unavailable)?;
    after.add(amount).ok_or(Error::Unavailable)?;
    let amount = amount.text();
    let after = after.text();
    Amount::canonical(&after).ok_or(Error::Unavailable)?;
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    sqlx::query("UPDATE wallet_balances SET bonus_balance=? WHERE user_id=?")
        .bind(&after)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?1,?2,?3,?3,'promo_code',?4,'active',?5,?5)")
        .bind(Uuid::now_v7().to_string()).bind(owner).bind(&amount).bind(&promo.id).bind(now).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO promo_wallet_credits(id,digest,user_id,promo_id,amount,recharge_balance,bonus_before,bonus_after,notes,created_at_us) VALUES(?,?,?,?,?,?,?,?,?,?)")
        .bind(Uuid::now_v7().to_string()).bind(&digest[..]).bind(owner).bind(&promo.id).bind(&amount).bind(recharge).bind(before).bind(after).bind(promo.notes.unwrap_or_default()).bind(now).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO promo_code_usages(id,promo_code_id,user_id,bonus_amount,used_us) VALUES(?,?,?,?,?)")
        .bind(Uuid::now_v7().to_string()).bind(&promo.id).bind(owner).bind(amount).bind(now).execute(&mut *tx).await?;
    sqlx::query("UPDATE promo_codes SET used_count=used_count+1,updated_us=? WHERE id=?")
        .bind(now)
        .bind(promo.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
