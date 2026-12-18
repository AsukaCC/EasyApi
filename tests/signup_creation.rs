use easyapi::{SignupCreationError, SignupEmailError, Store};

#[tokio::test]
async fn signup_persists_identity_limits_and_one_initial_bonus() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("signup.sqlite");
    let store = Store::open(&file).await.unwrap();
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(file))
            .await
            .unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        UPDATE user_creation_policy SET default_balance='2.00000001';
        INSERT INTO registration_settings VALUES('default_concurrency','9'),('default_user_rpm_limit','37')").execute(&db).await.unwrap();
    let hash = bcrypt::hash("synthetic signup password", 4).unwrap();
    let (id, _) = store
        .persist_email_signup("New@example.test", &hash, "", "", false)
        .await
        .unwrap();
    let user:(String,i64,i64,String) = sqlx::query_as("SELECT u.role,u.concurrency,u.rpm_limit,i.subject FROM users u JOIN email_login_identities i ON i.user_id=u.id WHERE u.id=?").bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(user, ("user".into(), 9, 37, "new@example.test".into()));
    let wallet:(String,String,Option<i64>,String) = sqlx::query_as("SELECT w.bonus_balance,w.total_recharged,g.expires_at_us,e.bonus_amount FROM wallet_balances w JOIN wallet_bonus_grants g USING(user_id) JOIN local_bonus_point_events e USING(user_id) WHERE w.user_id=? AND e.source_type='user_initial_balance'").bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(
        wallet,
        (
            "2.00000001".into(),
            "0.00000000".into(),
            None,
            "2.00000001".into()
        )
    );
    assert!(matches!(
        store
            .persist_email_signup("new@example.test", &hash, "", "", false)
            .await,
        Err(SignupCreationError::Email(SignupEmailError::Exists))
    ));
    sqlx::query("CREATE TRIGGER reject_signup_credit BEFORE INSERT ON signup_wallet_credits BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert!(
        store
            .persist_email_signup("rollback@example.test", &hash, "", "", false)
            .await
            .is_err()
    );
    let counts:(i64,i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM users),(SELECT count(*) FROM email_login_identities),(SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM signup_wallet_credits)").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (1, 1, 1, 1));
}
