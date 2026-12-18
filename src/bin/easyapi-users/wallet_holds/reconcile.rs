use super::Audit;
use anyhow::{Context, Result, ensure};
use easyapi::wallet::Amount;
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;

fn parse(s: &str) -> Result<Amount> {
    Amount::parse(s)
        .filter(|n| n.text() == s)
        .context("invalid hold bucket")
}
async fn sum_pair(db: &mut SqliteConnection, q: &str, id: &str) -> Result<(Amount, Amount)> {
    let mut rows = sqlx::query_as::<_, (String, String)>(q).bind(id).fetch(db);
    let (mut a, mut b) = (Amount::default(), Amount::default());
    while let Some((x, y)) = rows.try_next().await? {
        a.add(parse(&x)?).context("hold total overflow")?;
        b.add(parse(&y)?).context("hold total overflow")?;
    }
    Ok((a, b))
}

async fn check_refund_links(db: &mut SqliteConnection) -> Result<()> {
    let wrong:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_payment_refunds r JOIN legacy_wallet_holds h ON h.id=r.wallet_hold_id WHERE h.user_id<>r.user_id OR h.purpose<>'payment_refund' OR h.reference_id<>r.id)").fetch_one(&mut *db).await?;
    ensure!(!wrong, "payment refund wallet hold reference mismatch");
    let mut rows=sqlx::query_as::<_,(String,String,String,bool)>("SELECT h.bonus_amount,r.bonus_expired_offset,r.bonus_points,h.recharge_amount=r.base_points FROM legacy_payment_refunds r JOIN legacy_wallet_holds h ON h.id=r.wallet_hold_id").fetch(db);
    while let Some((frozen, offset, points, principal_matches)) = rows.try_next().await? {
        ensure!(
            principal_matches,
            "payment refund wallet hold principal mismatch"
        );
        let mut total = parse(&frozen)?;
        total
            .add(parse(&offset)?)
            .context("refund bonus overflow")?;
        ensure!(
            total == parse(&points)?,
            "payment refund wallet hold bonus mismatch"
        );
    }
    Ok(())
}
pub(super) async fn verify(
    db: &mut SqliteConnection,
    [holds, allocations, payment_refunds]: [i64; 3],
) -> Result<Audit> {
    let wrong:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_hold_allocations a JOIN legacy_wallet_holds h ON h.id=a.hold_id JOIN wallet_bonus_grants g ON g.id=a.bonus_grant_id WHERE g.user_id<>h.user_id)").fetch_one(&mut *db).await?;
    ensure!(!wrong, "wallet hold allocation owner mismatch");
    check_refund_links(db).await?;
    let mut audit = Audit {
        holds,
        allocations,
        payment_refunds,
        owners_with_difference: 0,
        grants_with_difference: 0,
        held_refunds_with_unallocated_bonus: 0,
    };
    let mut last = String::new();
    loop {
        let batch:Vec<(String,String,String,String,String)>=sqlx::query_as("SELECT id,purpose,status,bonus_amount,refunded_bonus_amount FROM legacy_wallet_holds WHERE id>? ORDER BY id LIMIT 128").bind(&last).fetch_all(&mut *db).await?;
        if batch.is_empty() {
            break;
        }
        for (id, purpose, status, bonus, returned) in batch {
            let (a, b) = sum_pair(
                db,
                "SELECT amount,refunded_amount FROM legacy_hold_allocations WHERE hold_id=?",
                &id,
            )
            .await?;
            let bonus = parse(&bonus)?;
            ensure!(
                a <= bonus && b <= parse(&returned)?,
                "hold allocation exceeds bonus split"
            );
            // Payment refunds may reserve signed bonus debt without a corresponding grant.
            if a != bonus && status == "held" && purpose == "payment_refund" {
                audit.held_refunds_with_unallocated_bonus += 1;
            }
            last = id;
        }
    }
    last.clear();
    loop {
        let batch: Vec<(String, String)> = sqlx::query_as(
            "SELECT id,frozen_amount FROM wallet_bonus_grants WHERE id>? ORDER BY id LIMIT 128",
        )
        .bind(&last)
        .fetch_all(&mut *db)
        .await?;
        if batch.is_empty() {
            break;
        }
        for (id, frozen) in batch {
            let (a,_)=sum_pair(db,"SELECT a.amount,'0.00000000' FROM legacy_hold_allocations a JOIN legacy_wallet_holds h ON a.hold_id=h.id WHERE a.bonus_grant_id=? AND h.status='held'",&id).await?;
            if a != parse(&frozen)? {
                ensure!(
                    sqlx::query("INSERT INTO legacy_hold_grant_differences VALUES(?,?,?)")
                        .bind(&id)
                        .bind(frozen)
                        .bind(a.text())
                        .execute(&mut *db)
                        .await?
                        .rows_affected()
                        == 1,
                    "missing grant allocation difference"
                );
                audit.grants_with_difference += 1;
            }
            last = id;
        }
    }
    last.clear();
    loop {
        let batch:Vec<(String,String,String)>=sqlx::query_as("SELECT user_id,frozen_bonus_balance,frozen_recharge_balance FROM wallet_balances WHERE user_id>? ORDER BY user_id LIMIT 128").bind(&last).fetch_all(&mut *db).await?;
        if batch.is_empty() {
            break;
        }
        for (id, bonus, recharge) in batch {
            let(a,b)=sum_pair(db,"SELECT bonus_amount,recharge_amount FROM legacy_wallet_holds WHERE user_id=? AND status='held'",&id).await?;
            let matches = a.text() == bonus && b.text() == recharge;
            audit.owners_with_difference += i64::from(!matches);
            ensure!(sqlx::query("INSERT INTO legacy_hold_openings(user_id,opening_bonus,opening_recharge,held_bonus,held_recharge,matches_opening) VALUES(?,?,?,?,?,?)").bind(&id).bind(bonus).bind(recharge).bind(a.text()).bind(b.text()).bind(matches).execute(&mut *db).await?.rows_affected()==1,"missing wallet hold opening");
            last = id;
        }
    }
    let complete:bool=sqlx::query_scalar("SELECT (SELECT count(*) FROM legacy_hold_openings)=(SELECT owners FROM legacy_grant_manifest WHERE singleton=1)").fetch_one(db).await?;
    ensure!(complete, "wallet hold owner count mismatch");
    Ok(audit)
}
