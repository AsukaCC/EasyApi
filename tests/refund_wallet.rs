use easyapi::wallet::{
    Amount, HoldSettlement, RefundHold, reserve_refund_funds, reserve_refund_points,
    settle_refund_funds, settle_refund_points,
};

#[tokio::test]
async fn refund_funds_rollback_together_and_replay_only_matching_requests() {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','fixture','user'),('i','i@example.test','fixture','user');
        UPDATE wallet_balances SET recharge_balance='4.00000000' WHERE user_id='u';
        INSERT INTO payment_history_records VALUES('order','o','u',1,NULL,'COMPLETED','balance','stripe','','','',X'00');
        INSERT INTO user_affiliates(user_id,aff_code,aff_quota,created_us,updated_us) VALUES('i','fixture','1.00000000',1,1);
        INSERT INTO user_affiliate_ledger(id,user_id,source_order_id,action,amount,created_us,updated_us)
        VALUES('a','i','o','accrue','1.00000000',1,1);").execute(&db).await.unwrap();
    let hold = RefundHold {
        user_id: "u",
        order_id: "o",
        refund_id: "r",
        fingerprint: "synthetic",
        source_grant_id: None,
        base: Amount::parse("2.00000000").unwrap(),
        bonus: Amount::default(),
        expired_offset: Amount::default(),
    };
    let one = Amount::parse("1.00000000").unwrap();
    let mut tx = db.begin().await.unwrap();
    assert!(
        reserve_refund_funds(&mut tx, &hold, Amount::parse("2.00000000").unwrap())
            .await
            .is_err()
    );
    let state:(String,i64,i64) = sqlx::query_as("SELECT recharge_balance,(SELECT count(*) FROM refund_point_holds),(SELECT count(*) FROM refund_fund_reservations) FROM wallet_balances WHERE user_id='u'")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(state, ("4.00000000".into(), 0, 0));
    let first = reserve_refund_funds(&mut tx, &hold, one).await.unwrap();
    assert!(first.wallet_hold_id.is_some());
    assert_eq!(first.inviter_id.as_deref(), Some("i"));
    tx.commit().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    assert_eq!(
        reserve_refund_funds(&mut tx, &hold, one).await.unwrap(),
        first
    );
    assert!(
        reserve_refund_funds(&mut tx, &hold, Amount::default())
            .await
            .is_err()
    );
    let conflicting = RefundHold { base: one, ..hold };
    assert!(
        reserve_refund_funds(&mut tx, &conflicting, one)
            .await
            .is_err()
    );
    let frozen: String =
        sqlx::query_scalar("SELECT frozen_recharge_balance FROM wallet_balances WHERE user_id='u'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(frozen, "2.00000000");
    // Break only the affiliate leg; catching the error must leave the member hold intact.
    sqlx::query(
        "UPDATE user_affiliate_ledger SET reserved_reversal_amount='0.00000000' WHERE id='a'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    assert!(
        settle_refund_funds(&mut tx, "r", "o", "u", HoldSettlement::Capture)
            .await
            .is_err()
    );
    let settlements: i64 = sqlx::query_scalar("SELECT count(*) FROM refund_point_settlements")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(settlements, 0);
    sqlx::query(
        "UPDATE user_affiliate_ledger SET reserved_reversal_amount='1.00000000' WHERE id='a'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    for _ in 0..2 {
        settle_refund_funds(&mut tx, "r", "o", "u", HoldSettlement::Capture)
            .await
            .unwrap();
    }
    assert!(
        settle_refund_funds(&mut tx, "r", "o", "u", HoldSettlement::Release)
            .await
            .is_err()
    );
    assert!(
        settle_refund_funds(&mut tx, "r", "o", "i", HoldSettlement::Capture)
            .await
            .is_err()
    );
    let entries:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM refund_point_settlements),(SELECT count(*) FROM user_affiliate_ledger WHERE action='reverse')").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(entries, (1, 1));
}

#[tokio::test]
async fn refund_hold_is_atomic_and_allocates_only_the_source_grant() {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','wallet@example.test','synthetic','user');
        UPDATE wallet_balances SET recharge_balance='4.00000000',bonus_balance='1.00000000' WHERE user_id='u';
        INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,status,created_at_us,updated_at_us)
        VALUES('source','u','1.00000000','0.25000000','fixture','active',0,0),('other','u','0.75000000','0.75000000','fixture','active',0,0);
        INSERT INTO payment_history_records VALUES('order','o','u',1,NULL,'COMPLETED','balance','stripe','','','',X'00');").execute(&db).await.unwrap();
    let hold = RefundHold {
        user_id: "u",
        order_id: "o",
        refund_id: "refund",
        fingerprint: "synthetic",
        source_grant_id: Some("source"),
        base: Amount::parse("3.00000000").unwrap(),
        bonus: Amount::parse("2.00000000").unwrap(),
        expired_offset: Amount::default(),
    };
    let mut tx = db.begin().await.unwrap();
    let id = reserve_refund_points(&mut tx, &hold)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        reserve_refund_points(&mut tx, &hold).await.unwrap(),
        Some(id)
    );
    let conflict = RefundHold {
        fingerprint: "changed",
        ..hold
    };
    assert!(reserve_refund_points(&mut tx, &conflict).await.is_err());
    let balances:(String,String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='u'").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        balances,
        (
            "1.00000000".into(),
            "-1.00000000".into(),
            "3.00000000".into(),
            "2.00000000".into()
        )
    );
    let allocated: String = sqlx::query_scalar(
        "SELECT allocated_bonus FROM refund_point_holds WHERE refund_id='refund'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(allocated, "0.25000000");
    let other: String =
        sqlx::query_scalar("SELECT remaining_amount FROM wallet_bonus_grants WHERE id='other'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(other, "0.75000000");
    tx.rollback().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM refund_point_holds")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let balance: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id='u'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(balance, "4.00000000");
    for (action, opposite, recharge_after, bonus_after, remaining, reversed) in [
        (
            HoldSettlement::Capture,
            HoldSettlement::Release,
            "1.00000000",
            "-1.00000000",
            "0.00000000",
            "0.25000000",
        ),
        (
            HoldSettlement::Release,
            HoldSettlement::Capture,
            "4.00000000",
            "1.00000000",
            "0.25000000",
            "0.00000000",
        ),
    ] {
        let mut tx = db.begin().await.unwrap();
        let hold_id = reserve_refund_points(&mut tx, &hold)
            .await
            .unwrap()
            .unwrap();
        for _ in 0..2 {
            settle_refund_points(&mut tx, "refund", &hold_id, action)
                .await
                .unwrap();
        }
        assert!(
            settle_refund_points(&mut tx, "refund", &hold_id, opposite)
                .await
                .is_err()
        );
        let wallet:(String,String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='u'").fetch_one(&mut *tx).await.unwrap();
        assert_eq!(
            wallet,
            (
                recharge_after.into(),
                bonus_after.into(),
                "0.00000000".into(),
                "0.00000000".into()
            )
        );
        let grant:(String,String,String)=sqlx::query_as("SELECT remaining_amount,reversed_amount,frozen_amount FROM wallet_bonus_grants WHERE id='source'").fetch_one(&mut *tx).await.unwrap();
        assert_eq!(
            grant,
            (remaining.into(), reversed.into(), "0.00000000".into())
        );
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM refund_wallet_events WHERE source_id='refund'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(events, 2);
        tx.rollback().await.unwrap();
    }
}
