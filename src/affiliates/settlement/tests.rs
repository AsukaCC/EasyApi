use super::*;
use crate::wallet::{
    Amount, capture_affiliate_reservation, release_affiliate_reservation,
    reserve_affiliate_reversal,
};

const DUE: i64 = 1_700_000_000_000_000;

async fn seed(store: &Store) -> anyhow::Result<()> {
    sqlx::raw_sql(
        "INSERT INTO users(id,email,password_hash,role) VALUES
            ('u','u@example.test','unused','user'),('i','i@example.test','unused','user');
         INSERT INTO payment_history_records VALUES
            ('order','o','u',1,NULL,'COMPLETED','balance','stripe','','','',X'00');
         INSERT INTO user_affiliates(user_id,aff_code,aff_frozen_quota,aff_history_quota,created_us,updated_us)
            VALUES('i','DEMO','7.00000001','8.00000001',1,1);",
    )
    .execute(&store.0)
    .await?;
    sqlx::query(
        "INSERT INTO user_affiliate_ledger
         (id,user_id,source_order_id,action,amount,reversed_amount,frozen_until_us,created_us,updated_us)
         VALUES ('order','i','o','accrue','5.00000000','1.00000000',?1,1,1),
                ('admin','i',NULL,'accrue','3.00000001','0.00000000',?2,1,1)",
    )
    .bind(DUE)
    .bind(DUE + 1)
    .execute(&store.0)
    .await?;
    Ok(())
}

async fn check(
    store: &Store,
    bonus: &str,
    pending: &str,
    frozen: &str,
    count: i64,
) -> anyhow::Result<()> {
    let balances: (String, String, String, String, String) = sqlx::query_as(
        "SELECT w.recharge_balance,w.bonus_balance,a.aff_quota,a.aff_frozen_quota,a.aff_history_quota
         FROM wallet_balances w JOIN user_affiliates a USING(user_id) WHERE user_id='i'",
    ).fetch_one(&store.0).await?;
    assert_eq!(
        balances,
        (
            "0.00000000".into(),
            bonus.into(),
            pending.into(),
            frozen.into(),
            "8.00000001".into()
        )
    );
    let events: (i64,i64,i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM wallet_bonus_grants WHERE source_type='affiliate_transfer' AND expires_at_us IS NULL),
                (SELECT count(*) FROM affiliate_wallet_credits WHERE source_type='affiliate_transfer'),
                (SELECT count(*) FROM user_affiliate_ledger WHERE action='transfer')",
    ).fetch_one(&store.0).await?;
    assert_eq!(events, (count, count, count));
    Ok(())
}

#[tokio::test]
async fn offline_credits_are_exact_at_the_cutoff_even_on_concurrent_replay() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.sqlite");
    let store = Store::open(&path).await?;
    seed(&store).await?;
    assert!(sweep(&store.0, DUE - 1).await.is_ok());
    check(&store, "0.00000000", "0.00000000", "7.00000001", 0).await?;
    let (first, second) = tokio::join!(sweep(&store.0, DUE), sweep(&store.0, DUE));
    assert!(first.is_ok() && second.is_ok());
    check(&store, "4.00000000", "0.00000000", "3.00000001", 1).await?;
    store.0.close().await;
    let reopened = Store::open(&path).await?;
    assert!(sweep(&reopened.0, DUE + 1).await.is_ok());
    assert!(sweep(&reopened.0, DUE + 1).await.is_ok());
    check(&reopened, "7.00000001", "0.00000000", "0.00000000", 2).await?;
    Ok(())
}

#[tokio::test]
async fn reserved_rebate_is_only_paid_on_refund_release() -> anyhow::Result<()> {
    for capture in [true, false] {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("test.sqlite")).await?;
        seed(&store).await?;
        let mut tx = store.0.begin().await?;
        let hold =
            reserve_affiliate_reversal(&mut tx, "r", "o", Amount::parse("1.50000000").unwrap())
                .await?
                .unwrap();
        assert_eq!(hold.wallet_target.units(), 0);
        tx.commit().await?;
        assert!(sweep(&store.0, DUE).await.is_ok());
        check(&store, "2.50000000", "1.50000000", "3.00000001", 1).await?;
        let mut tx = store.0.begin().await?;
        if capture {
            capture_affiliate_reservation(&mut tx, "r", "o").await?;
        } else {
            release_affiliate_reservation(&mut tx, "r", "o").await?;
        }
        tx.commit().await?;
        assert!(sweep(&store.0, DUE).await.is_ok());
        if capture {
            check(&store, "2.50000000", "0.00000000", "3.00000001", 1).await?;
        } else {
            check(&store, "4.00000000", "0.00000000", "3.00000001", 2).await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn refund_after_credit_never_takes_a_later_orders_frozen_rebate() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(&dir.path().join("test.sqlite")).await?;
    seed(&store).await?;
    assert!(sweep(&store.0, DUE).await.is_ok());
    let mut tx = store.0.begin().await?;
    let one = Amount::parse("1.00000000").unwrap();
    let hold = reserve_affiliate_reversal(&mut tx, "r", "o", one)
        .await?
        .unwrap();
    assert_eq!(hold.wallet_target.units(), one.units());
    tx.commit().await?;
    check(&store, "3.00000000", "0.00000000", "3.00000001", 1).await?;
    // The credited order is already secured by a wallet hold. The next
    // order must be paid in full even if that refund is still pending.
    assert!(sweep(&store.0, DUE + 1).await.is_ok());
    check(&store, "6.00000001", "0.00000000", "0.00000000", 2).await?;
    let mut tx = store.0.begin().await?;
    capture_affiliate_reservation(&mut tx, "r", "o").await?;
    tx.commit().await?;
    assert!(sweep(&store.0, DUE + 1).await.is_ok());
    check(&store, "6.00000001", "0.00000000", "0.00000000", 2).await?;
    Ok(())
}

#[tokio::test]
async fn fully_refunded_frozen_order_is_never_credited() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(&dir.path().join("test.sqlite")).await?;
    seed(&store).await?;
    let mut tx = store.0.begin().await?;
    reserve_affiliate_reversal(&mut tx, "r", "o", Amount::parse("4.00000000").unwrap()).await?;
    capture_affiliate_reservation(&mut tx, "r", "o").await?;
    tx.commit().await?;
    assert!(sweep(&store.0, DUE).await.is_ok());
    check(&store, "0.00000000", "0.00000000", "3.00000001", 0).await?;
    assert!(sweep(&store.0, DUE + 1).await.is_ok());
    check(&store, "3.00000001", "0.00000000", "0.00000000", 1).await?;
    Ok(())
}

#[tokio::test]
async fn failed_owner_rolls_back_without_stalling_legacy_balances_on_later_pages()
-> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(&dir.path().join("test.sqlite")).await?;
    seed(&store).await?;
    sqlx::raw_sql(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<70)
         INSERT INTO users(id,email,password_hash,role)
            SELECT 'z'||i,'z'||i||'@example.test','unused','user' FROM n;
         INSERT INTO user_affiliates(user_id,aff_code,aff_quota,aff_history_quota,created_us,updated_us)
            SELECT id,id,'0.00000001','0.00000001',1,1 FROM users WHERE id LIKE 'z%';
         UPDATE users SET deleted_at='2026-01-01' WHERE id='z1';
         CREATE TRIGGER stop_after_wallet BEFORE INSERT ON user_affiliate_ledger
            WHEN NEW.user_id='i' AND NEW.action='transfer' BEGIN SELECT RAISE(ABORT,'test'); END;
         INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);",
    ).execute(&store.0).await?;
    assert!(sweep(&store.0, DUE).await.is_ok());
    check(&store, "0.00000000", "0.00000000", "7.00000001", 0).await?;
    sqlx::query("UPDATE installation SET native_dispatch=1")
        .execute(&store.0)
        .await?;
    assert!(sweep(&store.0, DUE).await.is_err());
    check(&store, "0.00000000", "0.00000000", "7.00000001", 69).await?;
    let cutoff: i64 =
        sqlx::query_scalar("SELECT frozen_until_us FROM user_affiliate_ledger WHERE id='order'")
            .fetch_one(&store.0)
            .await?;
    assert_eq!(cutoff, DUE);
    sqlx::query("DROP TRIGGER stop_after_wallet")
        .execute(&store.0)
        .await?;
    assert!(sweep(&store.0, DUE).await.is_ok());
    check(&store, "4.00000000", "0.00000000", "3.00000001", 70).await?;
    Ok(())
}
