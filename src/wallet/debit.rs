//! Wallet effect of a trusted, already-priced usage event. Not an admission,
//! a reservation, or a complete settlement. No HTTP deserialization by design.
use super::{Amount, Balances};
use anyhow::{Context, ensure};
use sqlx::{Acquire, FromRow, Sqlite, SqliteConnection, Transaction};

pub struct UsageDebit<'a> {
    pub user_id: &'a str,
    pub key_id: &'a str,
    /// Stable digest of the resolved billing request ID, never a raw credential.
    pub request_tag: [u8; 32],
    /// Digest of the normalized server billing command, including usage and pricing.
    pub fingerprint: [u8; 32],
    pub cost: Amount,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DebitOutcome {
    Applied,
    AlreadyApplied,
}

/// The caller owns a BEGIN IMMEDIATE transaction and must commit the Key meters,
/// request receipt and usage log with this effect. On error even a caller that
/// catches it and commits cannot publish half a debit.
pub async fn apply_usage_debit(
    tx: &mut Transaction<'_, Sqlite>,
    debit: &UsageDebit<'_>,
) -> anyhow::Result<DebitOutcome> {
    let mut guard = tx.begin().await?;
    match apply(&mut guard, debit).await {
        Ok(outcome) => {
            guard.commit().await?;
            Ok(outcome)
        }
        Err(e) => {
            guard.rollback().await?;
            Err(e)
        }
    }
}

fn sub(a: Amount, b: Amount) -> anyhow::Result<Amount> {
    a.stored_sub(b).context("wallet amount out of range")
}

// The importer records one grant and one hold opening for every source user,
// including zero balances. A user created after this snapshot has neither.
// PG debits only the available portion of actual grants and charges the
// remainder to recharge. An audited difference in frozen funds does not
// prevent spending available funds or entitle the user to additional grants.
pub(crate) async fn usage_wallet_ready(
    db: &mut SqliteConnection,
    owner: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM installation i
            WHERE i.singleton=1 AND i.native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest))
         OR EXISTS(SELECT 1 FROM installation i
            JOIN legacy_usage_manifest h USING(singleton)
            JOIN legacy_usage_billing_manifest b USING(singleton,source_id)
            JOIN legacy_wallet_history_manifest w USING(singleton,source_id)
            JOIN legacy_point_manifest p USING(singleton,source_id)
            JOIN legacy_grant_manifest g ON g.singleton=i.singleton AND g.source_id=h.source_id
            JOIN legacy_hold_manifest f ON f.singleton=i.singleton AND f.source_id=h.source_id
            LEFT JOIN legacy_grant_openings go ON go.user_id=?1
            LEFT JOIN legacy_hold_openings ho ON ho.user_id=?1
            WHERE i.singleton=1 AND i.native_dispatch=0 AND p.records=w.records
              AND (go.user_id IS NULL)=(ho.user_id IS NULL))"
    ).bind(owner).fetch_one(db).await
}

async fn apply(db: &mut SqliteConnection, d: &UsageDebit<'_>) -> anyhow::Result<DebitOutcome> {
    let zero = Amount::default();
    ensure!(d.cost > zero, "wallet debit must be positive");
    let signed = sub(zero, d.cost)?.text();
    ensure!(
        usage_wallet_ready(db, d.user_id).await?,
        "usage wallet opening or source could not be reconciled"
    );
    let prior: Option<(String, Vec<u8>, String)> = sqlx::query_as("SELECT user_id,fingerprint,amount FROM wallet_usage_debits WHERE key_id=? AND request_tag=?")
        .bind(d.key_id).bind(&d.request_tag[..]).fetch_optional(&mut *db).await?;
    if let Some((owner, tag, amount)) = prior {
        ensure!(
            owner == d.user_id && tag == d.fingerprint && amount == signed,
            "conflicting wallet usage receipt"
        );
        return Ok(DebitOutcome::AlreadyApplied);
    }
    // A revoked key still identifies its owner for an already delivered response.
    let wallet: Balances = sqlx::query_as("SELECT w.* FROM wallet_balances w JOIN users u ON u.id=w.user_id AND u.deleted_at IS NULL JOIN personal_keys k ON k.user_id=u.id WHERE u.id=? AND k.id=?")
        .bind(d.user_id).bind(d.key_id).fetch_one(&mut *db).await?;
    let [recharge, bonus, _, _, total_recharged] =
        wallet.amounts().context("invalid wallet balances")?;
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let used = consume_grants(db, d.user_id, d.cost.min(bonus.positive()), now).await?;
    let recharge_used = sub(d.cost, used)?;
    let after = sub(recharge, recharge_used)?.text();
    let bonus_after = sub(bonus, used)?.text();
    let result = sqlx::query(
        "UPDATE wallet_balances SET recharge_balance=?,bonus_balance=? WHERE user_id=?",
    )
    .bind(&after)
    .bind(&bonus_after)
    .bind(d.user_id)
    .execute(&mut *db)
    .await?;
    ensure!(result.rows_affected() == 1, "wallet update failed");
    let entry = sqlx::query("INSERT INTO wallet_usage_debits(key_id,request_tag,user_id,fingerprint,amount,bonus_amount,recharge_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us,public_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(d.key_id).bind(&d.request_tag[..]).bind(d.user_id).bind(&d.fingerprint[..])
        .bind(signed).bind(sub(zero,used)?.text()).bind(sub(zero,recharge_used)?.text())
        .bind(wallet.recharge_balance).bind(after).bind(wallet.bonus_balance).bind(bonus_after).bind(now).bind(uuid::Uuid::now_v7().to_string())
        .execute(&mut *db).await?;
    ensure!(entry.rows_affected() == 1, "wallet receipt not written");
    let available = (recharge.units() + bonus.units() - d.cost.units()).max(0);
    super::low_notice::enqueue(db, d.user_id, available, d.cost, total_recharged, now).await?;
    Ok(DebitOutcome::Applied)
}

#[derive(FromRow)]
struct Grant {
    id: String,
    original_amount: String,
    remaining_amount: String,
    spent_amount: String,
    frozen_amount: String,
    reversed_amount: String,
    expired_amount: String,
}
impl Grant {
    fn amounts(&self) -> anyhow::Result<(Amount, Amount, Amount)> {
        let mut total = Amount::default();
        let parse = |s: &str| {
            Amount::canonical(s)
                .filter(|v| *v >= Amount::default())
                .context("invalid bonus grant amount")
        };
        let left = parse(&self.remaining_amount)?;
        let spent = parse(&self.spent_amount)?;
        let frozen = parse(&self.frozen_amount)?;
        for n in [
            left,
            spent,
            frozen,
            parse(&self.expired_amount)?,
            parse(&self.reversed_amount)?,
        ] {
            total.add(n).context("invalid bonus grant total")?;
        }
        ensure!(
            left > Amount::default() && total <= parse(&self.original_amount)?,
            "invalid bonus grant total"
        );
        Ok((left, spent, frozen))
    }
}

pub(crate) async fn consume_grants(
    db: &mut SqliteConnection,
    owner: &str,
    cap: Amount,
    now: i64,
) -> anyhow::Result<Amount> {
    allocate_grants(db, owner, cap, now, None).await
}

pub(super) async fn allocate_grants(
    db: &mut SqliteConnection,
    owner: &str,
    cap: Amount,
    now: i64,
    hold: Option<GrantHold<'_>>,
) -> anyhow::Result<Amount> {
    let zero = Amount::default();
    let mut need = cap;
    // Exhausted rows leave the partial index. A partially consumed row is
    // necessarily the final one, so keyset state and an unbounded Vec are unnecessary.
    while need > zero {
        let grants: Vec<Grant> = sqlx::query_as("SELECT * FROM wallet_bonus_grants WHERE user_id=? AND remaining_amount<>'0.00000000' ORDER BY created_at_us,id LIMIT 64")
            .bind(owner).fetch_all(&mut *db).await?;
        if grants.is_empty() {
            break;
        }
        for grant in grants {
            let (remaining, mut spent, mut frozen) = grant.amounts()?;
            let take = need.min(remaining);
            let left = sub(remaining, take)?;
            if let Some(hold) = hold {
                frozen.add(take).context("invalid frozen grant amount")?;
                let (sql, id) = match hold {
                    GrantHold::Subscription(id) => (
                        "INSERT INTO subscription_hold_allocations(hold_id,grant_id,amount) VALUES(?,?,?)",
                        id,
                    ),
                    GrantHold::AffiliateRefund(id) => (
                        "INSERT INTO affiliate_refund_wallet_allocations(refund_id,grant_id,amount) VALUES(?,?,?)",
                        id,
                    ),
                };
                sqlx::query(sql)
                    .bind(id)
                    .bind(&grant.id)
                    .bind(take.text())
                    .execute(&mut *db)
                    .await?;
            } else {
                spent.add(take).context("invalid grant spend")?;
            }
            let updated = sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount=?,spent_amount=?,frozen_amount=?,
                status=CASE WHEN ? THEN 'held' WHEN ? THEN 'spent' ELSE status END,updated_at_us=? WHERE id=? AND user_id=?")
                .bind(left.text()).bind(spent.text()).bind(frozen.text()).bind(hold.is_some()).bind(left == zero && frozen == zero).bind(now).bind(grant.id).bind(owner).execute(&mut *db).await?;
            ensure!(updated.rows_affected() == 1, "bonus grant update failed");
            need = sub(need, take)?;
            if need == zero {
                break;
            }
        }
    }
    sub(cap, need)
}

#[derive(Clone, Copy)]
pub(super) enum GrantHold<'a> {
    Subscription(&'a str),
    AffiliateRefund(&'a str),
}
