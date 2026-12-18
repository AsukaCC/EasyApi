use easyapi::{SignupEmailError, Store};

#[tokio::test]
async fn suffix_policy_shares_quota_across_siblings_and_preserves_private_suffixes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signup.sqlite");
    let _store = Store::open(&path).await.unwrap();
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("INSERT INTO registration_settings VALUES('registration_email_suffix_whitelist','[\"Exact.Example\",\"*.family.example\"]')").execute(&mut *tx).await.unwrap();
    for email in [
        "one@exact.example.",
        "two@family.example",
        "three@a.family.example",
    ] {
        assert_eq!(Store::check_signup_inbox(&mut tx, email).await, Ok(()));
    }
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "four@a.exact.example").await,
        Err(SignupEmailError::Suffix(vec![
            "@exact.example".into(),
            "*.family.example".into()
        ]))
    );
    sqlx::query("INSERT INTO registration_settings VALUES('registration_email_domain_quota_enabled','true')").execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('old','one@a.org.co.uk.','fixture','user'),('tenant','two@project.github.io','fixture','user')").execute(&mut *tx).await.unwrap();
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "three@b.org.co.uk").await,
        Err(SignupEmailError::DomainLimit)
    );
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "three@other.github.io").await,
        Ok(())
    );
    sqlx::query("UPDATE users SET deleted_at='archived' WHERE id='old'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "three@b.org.co.uk").await,
        Ok(())
    );
}

#[tokio::test]
async fn signup_checks_historical_aliases_archive_status_and_blacklist() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signup.sqlite");
    let _store = Store::open(&path).await.unwrap();
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role,status) VALUES('old',' Jo.Hn+history@GoogleMail.com. ','fixture','user','disabled'),('dots','a.b@example.test','fixture','user','active')").execute(&mut *tx).await.unwrap();
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "john@gmail.com").await,
        Err(SignupEmailError::Exists)
    );
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "ab@example.test").await,
        Ok(())
    );
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "A.B+new@example.test.").await,
        Err(SignupEmailError::Exists)
    );
    sqlx::query("UPDATE users SET deleted_at='archived' WHERE id='old'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "john@gmail.com").await,
        Ok(())
    );
    sqlx::query(
        "INSERT INTO registration_email_blacklist VALUES(0,'jo.hn@gmail.com','john@gmail.com')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "JO.HN+new@googlemail.com").await,
        Err(SignupEmailError::Blocked)
    );
    assert_eq!(
        Store::check_signup_inbox(&mut tx, "abc@oidc-connect.invalid").await,
        Err(SignupEmailError::Reserved)
    );
    tx.rollback().await.unwrap();
}
