use crate::Store;

#[tokio::test]
async fn failed_subscription_rolls_back_credit_and_retry_grants_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
    let mut tx = store.0.begin().await.unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role,concurrency) VALUES('owner','fixture@example.test','','user',2)").execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO auth_source_default_settings VALUES('auth_source_default_google_grant_on_first_bind','true'),('auth_source_default_google_balance','1.23456789'),('auth_source_default_google_concurrency','3'),('auth_source_default_google_subscriptions',?)")
        .bind(r#"[{"group_id":"00000000-0000-4000-8000-000000000004","validity_days":4}]"#).execute(&mut *tx).await.unwrap();
    super::attempt(&mut tx, "owner", "google", chrono_tz::UTC)
        .await
        .unwrap();
    let balance = sqlx::query_scalar::<_, String>(
        "SELECT bonus_balance FROM wallet_balances WHERE user_id='owner'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(balance, "0.00000000");
    sqlx::query("INSERT INTO groups(id,name,platform,subscription_type) VALUES('00000000-0000-4000-8000-000000000004','fixture','openai','subscription')").execute(&mut *tx).await.unwrap();
    for _ in 0..2 {
        super::attempt(&mut tx, "owner", "google", chrono_tz::UTC)
            .await
            .unwrap();
    }
    let after:(i64,String,i64,i64,i64)=sqlx::query_as("SELECT u.concurrency,w.bonus_balance,(SELECT count(*) FROM user_provider_default_grants),(SELECT count(*) FROM local_bonus_point_events WHERE source_type='auth_source_first_bind'),(SELECT count(*) FROM pending_subscriptions WHERE source_type='auth_first_bind') FROM users u JOIN wallet_balances w ON w.user_id=u.id WHERE u.id='owner'").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(after, (5, "1.23456789".into(), 1, 1, 1));
}
