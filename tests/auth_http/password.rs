use super::*;

#[tokio::test]
async fn change_password_verifies_owner_and_revokes_existing_sessions_atomically() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let second = login(&app, "b").await;
    let jwt = b["access_token"].as_str();
    let path = "user/password";
    let change = |old, new| Some(json!({"old_password":old,"new_password":new}));
    assert_eq!(api(&app, "PUT", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "PUT", path, change("test-password-only", "four"), jwt)
            .await
            .0,
        400
    );
    let wrong = api(
        &app,
        "PUT",
        path,
        change("incorrect", "changed-password"),
        jwt,
    )
    .await;
    assert_eq!(wrong.0, 400);
    assert_eq!(wrong.1["reason"], "PASSWORD_INCORRECT");
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            change("test-password-only", "changed-password"),
            jwt
        )
        .await
        .0,
        403
    );
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        api(
            &app,
            "PUT",
            path,
            change("test-password-only", "abcdef"),
            jwt
        ),
        api(
            &app,
            "PUT",
            path,
            change("test-password-only", "abcdef"),
            second["access_token"].as_str()
        )
    );
    let (saved, loser) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!(saved.0, 200);
    assert_eq!(
        saved.1["data"],
        json!({"message":"Password changed successfully"})
    );
    assert_eq!(loser.0, 401);
    for session in [&b, &second] {
        assert_eq!(
            api(
                &app,
                "GET",
                "auth/me",
                None,
                session["access_token"].as_str()
            )
            .await
            .0,
            401
        );
        assert_eq!(
            api(
                &app,
                "POST",
                "auth/refresh",
                Some(json!({"refresh_token":session["refresh_token"]})),
                None
            )
            .await
            .0,
            401
        );
    }
    assert_eq!(
        api(&app, "GET", "auth/me", None, a["access_token"].as_str())
            .await
            .0,
        200
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT token_version FROM users WHERE id='b'")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    for (password, status) in [("test-password-only", 401), ("abcdef", 200)] {
        assert_eq!(
            api(
                &app,
                "POST",
                "auth/login",
                Some(json!({"email":"b@example.test","password":password})),
                None
            )
            .await
            .0,
            status
        );
    }
}
