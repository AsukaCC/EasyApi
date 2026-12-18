use easyapi::{Store, VerificationCodeError};

#[tokio::test]
async fn signup_code_is_case_insensitive_single_use_and_capped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sqlite");
    let store = Store::open(&path).await.unwrap();
    let address = "Member@example.test";
    let code = store.issue_signup_code(address).await.unwrap();
    assert_eq!(code.for_delivery().len(), 6);
    assert!(code.for_delivery().bytes().all(|b| b.is_ascii_digit()));
    assert!(matches!(
        store.issue_signup_code("member@example.test").await,
        Err(VerificationCodeError::Cooldown)
    ));
    for _ in 0..4 {
        assert_eq!(
            store.consume_signup_code(address, "wrong").await,
            Err(VerificationCodeError::Invalid)
        );
    }
    let check = || store.consume_signup_code("member@example.test", code.for_delivery());
    let (first, second) = tokio::join!(check(), check());
    assert!(matches!(
        (first, second),
        (Ok(()), Err(VerificationCodeError::Invalid))
            | (Err(VerificationCodeError::Invalid), Ok(()))
    ));
    let new_code = store.issue_signup_code(address).await.unwrap();
    for _ in 0..4 {
        assert_eq!(
            store.consume_signup_code(address, "wrong").await,
            Err(VerificationCodeError::Invalid)
        );
    }
    assert_eq!(
        store.consume_signup_code(address, "wrong").await,
        Err(VerificationCodeError::Attempts)
    );
    assert_eq!(
        store
            .consume_signup_code(address, new_code.for_delivery())
            .await,
        Err(VerificationCodeError::Attempts)
    );
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
    sqlx::query("UPDATE signup_verification_codes SET issued_us=issued_us-900000000")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        store
            .consume_signup_code(address, new_code.for_delivery())
            .await,
        Err(VerificationCodeError::Invalid)
    );
    let replacement = store.issue_signup_code(address).await.unwrap();
    store
        .consume_signup_code(address, replacement.for_delivery())
        .await
        .unwrap();
}
