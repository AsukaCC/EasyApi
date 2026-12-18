use crate::{Store, wallet::Amount};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::{collections::HashSet, sync::Arc};
use tokio::sync::Mutex;

#[derive(Clone, Default)]
pub(super) struct Workers(Arc<Mutex<HashSet<String>>>);

impl Workers {
    pub(super) async fn resume(&self, store: Store, id: String) {
        if !self.0.lock().await.insert(id.clone()) {
            return;
        }
        let workers = self.clone();
        tokio::spawn(async move {
            let mut first = true;
            loop {
                match batch(&store, &id, first).await {
                    Ok(true) => break,
                    Ok(false) => {
                        first = false;
                        tokio::task::yield_now().await;
                    }
                    Err(_) => {
                        if sqlx::query("UPDATE affiliate_reward_backfill_runs SET status='failed',error_message='Affiliate reward batch failed',completed_us=?1,updated_us=?1 WHERE id=?2 AND status IN ('pending','running')")
                            .bind(now()).bind(&id).execute(&store.0).await.is_err() {
                            eprintln!("Could not persist affiliate backfill failure");
                        }
                        break;
                    }
                }
            }
            workers.0.lock().await.remove(&id);
        });
    }
}
fn now() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}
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

async fn batch(store: &Store, id: &str, first: bool) -> Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let time = now();
    let row:Option<(String,String,String,String)>=sqlx::query_as("UPDATE affiliate_reward_backfill_runs SET status='running',started_us=coalesce(started_us,?1),updated_us=?1 WHERE id=?2 AND status IN ('pending','running') RETURNING inviter_points,invitee_points,inviter_points_granted,invitee_points_granted")
        .bind(time).bind(id).fetch_optional(&mut *tx).await?;
    let Some((inviter, invitee, inviter_total, invitee_total)) = row else {
        return Ok(true);
    };
    let rewards = [amount(&inviter)?, amount(&invitee)?];
    let mut totals = [amount(&inviter_total)?, amount(&invitee_total)?];
    let mut counts = [0i64; 2];
    if first {
        check_imported_receipts(&mut tx).await?;
    }
    let mut rows:Vec<(String,String)>=sqlx::query_as("SELECT a.user_id,a.inviter_id FROM user_affiliates a JOIN users e ON e.id=a.user_id AND e.deleted_at IS NULL JOIN users i ON i.id=a.inviter_id AND i.deleted_at IS NULL WHERE a.binding_reward_version=0 ORDER BY a.user_id LIMIT 101")
        .fetch_all(&mut *tx).await?;
    let done = rows.len() <= 100;
    rows.truncate(100);
    for (source, inviter_id) in &rows {
        for (side, (owner, kind)) in [
            (inviter_id, "affiliate_binding_inviter_reward"),
            (source, "affiliate_binding_invitee_reward"),
        ]
        .into_iter()
        .enumerate()
        {
            if credit(
                &mut tx,
                owner,
                CreditSource::Binding { kind, source },
                rewards[side],
                time,
            )
            .await?
            {
                counts[side] += 1;
                totals[side] = sum(totals[side], rewards[side])?;
            }
        }
        sqlx::query(
            "UPDATE user_affiliates SET binding_reward_version=1,updated_us=? WHERE user_id=?",
        )
        .bind(time)
        .bind(source)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE affiliate_reward_backfill_runs SET processed_relations=processed_relations+?,inviter_grants=inviter_grants+?,invitee_grants=invitee_grants+?,inviter_points_granted=?,invitee_points_granted=?,status=?,completed_us=?,updated_us=? WHERE id=?")
        .bind(rows.len() as i64).bind(counts[0]).bind(counts[1]).bind(totals[0].text()).bind(totals[1].text())
        .bind(if done {"completed"}else{"running"}).bind(done.then_some(time)).bind(time).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(done)
}
