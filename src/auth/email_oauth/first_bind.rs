use crate::{
    Store,
    subscription_defaults::{self, Source},
    wallet::Amount,
};
use chrono_tz::Tz;
use sha2::{Digest, Sha256};
use sqlx::{Acquire, Sqlite, SqliteConnection, Transaction};
use uuid::Uuid;

#[cfg(test)]
mod tests;

pub(super) async fn attempt(
    tx: &mut Transaction<'_, Sqlite>,
    owner: &str,
    provider: &str,
    zone: Tz,
) -> Result<(), sqlx::Error> {
    let mut grant = tx.begin().await?;
    match apply(&mut grant, owner, provider, zone).await {
        Ok(()) => grant.commit().await,
        Err(_) => {
            grant.rollback().await?;
            eprintln!("first bind defaults were rolled back");
            Ok(())
        }
    }
}

pub(in crate::auth) async fn apply(
    tx: &mut Transaction<'_, Sqlite>,
    owner: &str,
    provider: &str,
    zone: Tz,
) -> Result<(), sqlx::Error> {
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let recorded=sqlx::query("INSERT INTO user_provider_default_grants(id,user_id,provider_type,grant_reason,granted_us,created_us)
        SELECT ?1,?2,?3,'first_bind',?4,?4 WHERE EXISTS(SELECT 1 FROM auth_source_default_settings WHERE name=?5 AND value='true')
        ON CONFLICT(user_id,provider_type,grant_reason) DO NOTHING")
        .bind(Uuid::now_v7().to_string()).bind(owner).bind(provider).bind(now).bind(format!("auth_source_default_{provider}_grant_on_first_bind"))
        .execute(&mut **tx).await?;
    if recorded.rows_affected() == 0 {
        return Ok(());
    }
    let plan = Store::provider_defaults(tx, provider, "grant_on_first_bind").await?;
    if plan.balance > Amount::default() {
        credit(
            tx,
            owner,
            provider,
            plan.balance,
            plan.bonus_validity_days,
            now,
        )
        .await?;
    }
    if plan.concurrency != 0 {
        sqlx::query("UPDATE users SET concurrency=concurrency+? WHERE id=?")
            .bind(plan.concurrency)
            .bind(owner)
            .execute(&mut **tx)
            .await?;
    }
    for item in plan.subscriptions.as_array().into_iter().flatten() {
        let group = item["group_id"]
            .as_str()
            .ok_or_else(|| sqlx::Error::Protocol("missing default group".into()))?;
        let days = item["validity_days"]
            .as_i64()
            .ok_or_else(|| sqlx::Error::Protocol("missing subscription validity".into()))?;
        let result =
            subscription_defaults::grant(tx, owner, group, days, zone, Source::FirstBind(provider))
                .await?;
        if !matches!(result, "direct" | "pending" | "reused") {
            return Err(sqlx::Error::Protocol(
                "first bind subscription rejected".into(),
            ));
        }
    }
    Ok(())
}

async fn credit(
    db: &mut SqliteConnection,
    owner: &str,
    provider: &str,
    amount: Amount,
    days: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    let digest = Sha256::digest(format!("wallet-auth-first-bind:{owner}:{provider}"));
    let migrated: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE digest=?)")
            .bind(&digest[..])
            .fetch_one(&mut *db)
            .await?;
    if migrated {
        return Ok(());
    }
    let (recharge, before): (String, String) = sqlx::query_as(
        "SELECT recharge_balance,bonus_balance FROM wallet_balances WHERE user_id=?",
    )
    .bind(owner)
    .fetch_one(&mut *db)
    .await?;
    let invalid = || sqlx::Error::Protocol("invalid first bind credit".into());
    let mut after = Amount::canonical(&before).ok_or_else(invalid)?;
    after.add(amount).ok_or_else(invalid)?;
    let after = after.text();
    Amount::canonical(&after).ok_or_else(invalid)?;
    let expires = days
        .checked_mul(86_400_000_000)
        .and_then(|t| now.checked_add(t))
        .ok_or_else(invalid)?;
    let amount = amount.text();
    sqlx::query("UPDATE wallet_balances SET bonus_balance=? WHERE user_id=?")
        .bind(&after)
        .bind(owner)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us,expires_at_us) VALUES(?1,?2,?3,?3,'auth_source_first_bind',?4,'active',?5,?5,?6)")
        .bind(Uuid::now_v7().to_string()).bind(owner).bind(&amount).bind(provider).bind(now).bind(expires).execute(&mut *db).await?;
    sqlx::query("INSERT INTO first_bind_wallet_credits(id,user_id,provider,amount,recharge_balance,bonus_before,bonus_after,created_at_us) VALUES(?,?,?,?,?,?,?,?)")
        .bind(Uuid::now_v7().to_string()).bind(owner).bind(provider).bind(amount).bind(recharge).bind(before).bind(after).bind(now).execute(db).await?;
    Ok(())
}
