use easyapi::wallet::{
    HoldSettlement, settle_imported_affiliate_hold, settle_imported_refund_points,
};

#[tokio::test]
async fn imported_refund_hold_preserves_unallocated_bonus_and_is_idempotent() {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','fixture','user');
        UPDATE wallet_balances SET frozen_recharge_balance='2.00000000',frozen_bonus_balance='1.00000000' WHERE user_id='u';
        INSERT INTO payment_history_records VALUES('order','o','u',1,NULL,'REFUND_PENDING','balance','stripe','','','',X'00');
        INSERT INTO legacy_wallet_holds VALUES('h','u','payment_refund','r','held','3.00000000','1.00000000','2.00000000','0.00000000','0.00000000','0.00000000',1,1);
        INSERT INTO legacy_payment_refunds VALUES('r','o','u',NULL,'h','ADMIN','PENDING','CNY','2','2','0','0','0','2','2.00000000','1.00000000','0.00000000','0.00000000','2','0','0','2','1','0',1,NULL,1,1,NULL);
        INSERT INTO legacy_hold_openings VALUES('u','1.00000000','2.00000000','1.00000000','2.00000000',1);
        INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,frozen_amount,source_type,status,created_at_us,updated_at_us)
        VALUES('g','u','0.50000000','0.00000000','0.50000000','fixture','held',0,0);
        INSERT INTO legacy_hold_allocations VALUES('a','h','g','0.50000000','0.00000000',1);").execute(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('i','i@example.test','fixture','user');
        UPDATE wallet_balances SET frozen_recharge_balance='0.25000000',frozen_bonus_balance='0.50000000' WHERE user_id='i';
        UPDATE legacy_payment_refunds SET affiliate_rebate_points='1.00000000' WHERE id='r';
        INSERT INTO user_affiliate_ledger(id,user_id,source_order_id,source_user_id,action,amount,created_us,updated_us)
        VALUES('accrual','i','o','u','accrue','1.00000000',1,1);
        INSERT INTO legacy_hold_openings VALUES('i','0.50000000','0.25000000','0.50000000','0.25000000',1);
        INSERT INTO legacy_wallet_holds VALUES('ih','i','affiliate_refund','r','held','0.75000000','0.50000000','0.25000000','0.00000000','0.00000000','0.00000000',1,1);
        INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,frozen_amount,source_type,status,created_at_us,updated_at_us)
        VALUES('ig','i','0.50000000','0.00000000','0.50000000','fixture','held',0,0);
        INSERT INTO legacy_hold_allocations VALUES('ia','ih','ig','0.50000000','0.00000000',1);").execute(&db).await.unwrap();
    for (action, opposite, base, bonus, remaining, reversed) in [
        (
            HoldSettlement::Capture,
            HoldSettlement::Release,
            "0.00000000",
            "0.00000000",
            "0.00000000",
            "0.50000000",
        ),
        (
            HoldSettlement::Release,
            HoldSettlement::Capture,
            "2.00000000",
            "1.00000000",
            "0.50000000",
            "0.00000000",
        ),
    ] {
        let mut tx = db.begin().await.unwrap();
        assert!(
            easyapi::wallet::settle_imported_affiliate_reversal(&mut tx, "r", "o", "u", action)
                .await
                .is_err()
        );
        sqlx::query("UPDATE user_affiliate_ledger SET reserved_reversal_amount='1.00000000' WHERE id='accrual'").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,aff_frozen_quota,created_us,updated_us) VALUES('i','fixture','0.10000000',1,1)").execute(&mut *tx).await.unwrap();
        for _ in 0..2 {
            easyapi::wallet::settle_imported_affiliate_reversal(&mut tx, "r", "o", "u", action)
                .await
                .unwrap();
        }
        let (rebate_reversed,debits):(String,i64)=sqlx::query_as("SELECT reversed_amount,(SELECT count(*) FROM affiliate_refund_wallet_events WHERE refund_id='r' AND action='debit' AND amount='-0.15000000') FROM user_affiliate_ledger WHERE id='accrual'")
            .fetch_one(&mut *tx).await.unwrap();
        if action == HoldSettlement::Capture {
            assert_eq!((rebate_reversed, debits), ("1.00000000".into(), 1));
        } else {
            assert_eq!((rebate_reversed, debits), ("0.00000000".into(), 0));
        }
        assert!(
            settle_imported_affiliate_hold(&mut tx, "r", "o", "u", "u", action)
                .await
                .is_err()
        );
        for _ in 0..2 {
            let amount = settle_imported_affiliate_hold(&mut tx, "r", "o", "u", "i", action)
                .await
                .unwrap();
            assert_eq!(amount.text(), "0.75000000");
        }
        assert!(
            settle_imported_affiliate_hold(&mut tx, "r", "o", "u", "i", opposite)
                .await
                .is_err()
        );
        let events:i64=sqlx::query_scalar("SELECT count(*) FROM refund_hold_point_events WHERE user_id='i' AND source_type='affiliate_refund' AND source_id='r'").fetch_one(&mut *tx).await.unwrap();
        assert_eq!(events, 1);
        for _ in 0..2 {
            settle_imported_refund_points(&mut tx, "r", "o", "u", action)
                .await
                .unwrap();
        }
        assert!(
            settle_imported_refund_points(&mut tx, "r", "o", "u", opposite)
                .await
                .is_err()
        );
        let balances:(String,String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='u'").fetch_one(&mut *tx).await.unwrap();
        assert_eq!(
            balances,
            (
                base.into(),
                bonus.into(),
                "0.00000000".into(),
                "0.00000000".into()
            )
        );
        let grant: (String, String) = sqlx::query_as(
            "SELECT remaining_amount,reversed_amount FROM wallet_bonus_grants WHERE id='g'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(grant, (remaining.into(), reversed.into()));
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM refund_wallet_events WHERE source_id='r' AND user_id='u'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(count, 1);
        tx.rollback().await.unwrap();
    }
}
