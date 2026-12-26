use crate::wallet::Amount;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

fn amount(raw: &str) -> Result<Amount> {
    Amount::canonical(raw).context("invalid wallet amount")
}
fn sum(mut a: Amount, b: Amount) -> Result<Amount> {
    a.add(b).context("wallet amount overflow")?;
    amount(&a.text())
}

pub(super) enum CreditSource<'a> {
    Binding { kind: &'a str, source: &'a str },
    Transfer { grant_id: &'a str },
}

pub(super) async fn credit(
    db: &mut SqliteConnection,
    user: &str,
    origin: CreditSource<'_>,
    points: Amount,
    time: i64,
) -> Result<bool> {
    if points == Amount::default() {
        return Ok(false);
    }
    ensure!(points > Amount::default(), "negative reward");
    let (kind, grant_id, grant_source, wallet_source, receipt) = match origin {
        CreditSource::Binding { kind, source } => (
            kind,
            uuid::Uuid::now_v7().to_string(),
            source,
            source,
            format!("wallet-credit:{kind}:{source}"),
        ),
        CreditSource::Transfer { grant_id } => (
            "affiliate_transfer",
            grant_id.to_owned(),
            grant_id,
            user,
            format!("wallet-affiliate-transfer:{grant_id}"),
        ),
    };
    let digest = Sha256::digest(receipt);
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_wallet_idempotency WHERE digest=?1) OR EXISTS(SELECT 1 FROM affiliate_wallet_credits WHERE digest=?1)")
        .bind(&digest[..]).fetch_one(&mut *db).await?;
    if exists {
        return Ok(false);
    }
    let (recharge, before): (String, String) = sqlx::query_as(
        "SELECT recharge_balance,bonus_balance FROM wallet_balances WHERE user_id=?",
    )
    .bind(user)
    .fetch_one(&mut *db)
    .await?;
    let after = sum(amount(&before)?, points)?.text();
    let value = points.text();
    sqlx::query("UPDATE wallet_balances SET bonus_balance=? WHERE user_id=?")
        .bind(&after)
        .bind(user)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?1,?2,?3,?3,?4,?5,'active',?6,?6)")
        .bind(grant_id).bind(user).bind(&value).bind(kind).bind(grant_source).bind(time).execute(&mut *db).await?;
    sqlx::query("INSERT INTO affiliate_wallet_credits(id,digest,user_id,source_type,source_id,amount,recharge_balance,bonus_before,bonus_after,created_at_us) VALUES(?,?,?,?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&digest[..]).bind(user).bind(kind).bind(wallet_source).bind(value).bind(recharge).bind(before).bind(after).bind(time).execute(db).await?;
    Ok(true)
}

pub(super) async fn check_imported_receipts(db: &mut SqliteConnection) -> Result<()> {
    let incomplete:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_wallet_history h WHERE NOT EXISTS(SELECT 1 FROM legacy_wallet_idempotency k WHERE k.transaction_id=h.id))").fetch_one(db).await?;
    ensure!(!incomplete, "missing imported wallet receipts");
    Ok(())
}
