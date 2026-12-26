use easyapi::Store;

#[tokio::test]
async fn email_signup_resolves_source_grants_in_the_creation_transaction() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("signup.sqlite");
    let _store = Store::open(&file).await.unwrap();
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(file))
            .await
            .unwrap();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let group = "00000000-0000-4000-8000-000000000004";
    let subscriptions = serde_json::json!([{"group_id":group,"validity_days":7}]);
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE user_creation_policy SET default_balance='8.00000001',subscriptions=?")
        .bind(subscriptions.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO registration_settings VALUES('default_concurrency','11'),('default_user_rpm_limit','35'),('bonus_balance_default_validity_days','87')").execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO auth_source_default_settings VALUES('auth_source_default_email_grant_on_first_bind','true'),('auth_source_default_email_balance','0'),('auth_source_default_email_concurrency','5')")
        .execute(&mut *tx).await.unwrap();
    let global = Store::email_signup_defaults(&mut tx).await.unwrap();
    assert_eq!(global.balance.text(), "8.00000001");
    assert_eq!(
        (
            global.concurrency,
            global.rpm_limit,
            global.bonus_validity_days
        ),
        (11, 35, 87)
    );
    sqlx::query("INSERT INTO auth_source_default_settings VALUES('auth_source_default_email_grant_on_signup','true')").execute(&mut *tx).await.unwrap();
    let source = Store::email_signup_defaults(&mut tx).await.unwrap();
    assert_eq!(source.balance.text(), "0.00000000");
    assert_eq!(
        (
            source.concurrency,
            source.rpm_limit,
            source.bonus_validity_days
        ),
        (5, 35, 87)
    );
    sqlx::query("UPDATE auth_source_default_settings SET value='1.00000001' WHERE name='auth_source_default_email_balance'").execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO auth_source_default_settings VALUES('auth_source_default_email_bonus_validity_days','3'),('auth_source_default_email_subscriptions',?)")
        .bind(serde_json::json!([{"group_id":group,"validity_days":40000}]).to_string()).execute(&mut *tx).await.unwrap();
    let changed = Store::email_signup_defaults(&mut tx).await.unwrap();
    assert_eq!(changed.balance.text(), "1.00000001");
    assert_eq!(changed.bonus_validity_days, 3);
    // Legacy subscription settings must not affect the active signup limits.
    assert_eq!((changed.concurrency, changed.rpm_limit), (5, 35));
}
