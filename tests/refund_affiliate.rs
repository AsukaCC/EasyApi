use easyapi::wallet::{
    Amount, capture_affiliate_reservation, release_affiliate_reservation,
    reserve_affiliate_reversal,
};

#[tokio::test]
async fn affiliate_reservation_excludes_prior_claims_and_releases_its_own_rows() {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','test','user'),('i','i@example.test','test','user');
        INSERT INTO payment_history_records VALUES('order','o','u',1,NULL,'COMPLETED','balance','stripe','','','',X'00');
        INSERT INTO user_affiliates(user_id,aff_code,aff_quota,aff_frozen_quota,created_us,updated_us) VALUES('i','fixture','2.00000000','1.00000000',1,1);
        INSERT INTO user_affiliate_ledger(id,user_id,source_order_id,action,amount,reserved_reversal_amount,created_us,updated_us) VALUES
        ('a','i','o','accrue','2.00000000','1.00000000',1,1),('b','i','o','accrue','5.00000000','0.00000000',2,2);").execute(&db).await.unwrap();
    sqlx::raw_sql("UPDATE wallet_balances SET recharge_balance='1.00000000',bonus_balance='0.50000000' WHERE user_id='i';
        INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,status,created_at_us,updated_at_us)
        VALUES('g','i','0.50000000','0.50000000','fixture','active',1,1);").execute(&db).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let requested = Amount::parse("4.00000000").unwrap();
    let over = Amount::parse("9.00000000").unwrap();
    assert!(
        reserve_affiliate_reversal(&mut tx, "r", "o", over)
            .await
            .is_err()
    );
    for _ in 0..2 {
        let reservation = reserve_affiliate_reversal(&mut tx, "r", "o", requested)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reservation.inviter_id, "i");
        assert_eq!(reservation.wallet_target.text(), "2.00000000");
    }
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT reserved_reversal_amount FROM user_affiliate_ledger ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rows, ["2.00000000", "3.00000000"]);
    let frozen:(String,String)=sqlx::query_as("SELECT frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='i'").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(frozen, ("1.00000000".into(), "0.50000000".into()));
    for _ in 0..2 {
        release_affiliate_reservation(&mut tx, "r", "o")
            .await
            .unwrap();
    }
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT reserved_reversal_amount FROM user_affiliate_ledger ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rows, ["1.00000000", "0.00000000"]);
    let restored:(String,String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='i'").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        restored,
        (
            "1.00000000".into(),
            "0.50000000".into(),
            "0.00000000".into(),
            "0.00000000".into()
        )
    );
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM affiliate_refund_wallet_events WHERE refund_id='r'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(events, 2);
    let grant: (String, String) = sqlx::query_as(
        "SELECT remaining_amount,frozen_amount FROM wallet_bonus_grants WHERE id='g'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(grant, ("0.50000000".into(), "0.00000000".into()));
    assert!(
        reserve_affiliate_reversal(&mut tx, "r", "o", requested)
            .await
            .is_err()
    );
    assert!(
        capture_affiliate_reservation(&mut tx, "r", "o")
            .await
            .is_err()
    );
    reserve_affiliate_reversal(&mut tx, "r2", "o", requested)
        .await
        .unwrap();
    // The rebate pool changed between reservation and the provider callback.
    sqlx::query("UPDATE user_affiliates SET aff_quota='0.75000000' WHERE user_id='i'")
        .execute(&mut *tx)
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            capture_affiliate_reservation(&mut tx, "r2", "o")
                .await
                .unwrap(),
            "i"
        );
    }
    assert!(
        release_affiliate_reservation(&mut tx, "r2", "o")
            .await
            .is_err()
    );
    let wallet:(String,String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='i'")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        wallet,
        (
            "-0.75000000".into(),
            "0.00000000".into(),
            "0.00000000".into(),
            "0.00000000".into()
        )
    );
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM user_affiliate_ledger WHERE action='reverse' AND user_id='i' AND source_order_id='o' AND source_user_id='u' AND amount='4.00000000'")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(count, 1);
    let entries: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM affiliate_refund_wallet_history WHERE source_id='r2' ORDER BY action",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(entries, ["capture", "debit", "hold"]);
    let amounts: (String, String) = sqlx::query_as(
        "SELECT reserved_reversal_amount,reversed_amount FROM user_affiliate_ledger WHERE id='a'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(amounts, ("1.00000000".into(), "1.00000000".into()));
    let grant: (String, String) =
        sqlx::query_as("SELECT status,reversed_amount FROM wallet_bonus_grants WHERE id='g'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(grant, ("reversed".into(), "0.50000000".into()));
}
