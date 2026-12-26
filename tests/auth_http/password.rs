use super::*;

#[tokio::test]
async fn change_password_verifies_owner_and_revokes_existing_sessions_atomically() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let second = login(&app, "b").await;
    let jwt = b["access_token"].as_str();
    let path = "user/password";
    let change = |old: &str, new: &str| Some(json!({"old_password":old,"new_password":new}));
    assert_eq!(api(&app, "PUT", path, None, None).await.0, 401);
    for (new, reason) in [
        ("abc123", "PASSWORD_TOO_SHORT"),
        ("一二三四五六7", "PASSWORD_TOO_SHORT"),
        ("abcdefgh", "PASSWORD_TOO_WEAK"),
        ("12345678", "PASSWORD_TOO_WEAK"),
        (&("字".repeat(24) + "1"), "PASSWORD_TOO_LONG"),
    ] {
        let invalid = api(&app, "PUT", path, change("test-password-only", new), jwt).await;
        assert_eq!(invalid.0, 400);
        assert_eq!(invalid.1["reason"], reason);
    }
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
            change("test-password-only", "abcdef12"),
            jwt
        ),
        api(
            &app,
            "PUT",
            path,
            change("test-password-only", "abcdef12"),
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
    for (password, status) in [("test-password-only", 401), ("abcdef12", 200)] {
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

#[tokio::test]
async fn admin_password_policy_leaves_legacy_credentials_usable_on_blank_edits() {
    let user = "00000000-0000-4000-8000-000000000010";
    let (_dir, app, db) = fixture_with_ids("a", user).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let old = "x".repeat(6);
    sqlx::query("UPDATE users SET password_hash=? WHERE id=?")
        .bind(bcrypt::hash(&old, 4).unwrap())
        .bind(user)
        .execute(&db)
        .await
        .unwrap();

    let path = format!("admin/users/{user}");
    for (method, url, payload) in [
        (
            "POST",
            "admin/users",
            json!({"email":"new@example.test","password":"3".repeat(10)}),
        ),
        ("PUT", path.as_str(), json!({"password":"a".repeat(10)})),
    ] {
        let result = api(&app, method, url, Some(payload), jwt).await;
        assert_eq!(result.0, 400);
        assert_eq!(result.1["reason"], "PASSWORD_TOO_WEAK");
    }
    let edit = api(
        &app,
        "PUT",
        &path,
        Some(json!({"password":"","username":"updated"})),
        jwt,
    )
    .await;
    assert_eq!(edit.0, 200);
    let login = request(
        &app,
        "login",
        Some(json!({"email":format!("{user}@example.test"),"password":old})),
        None,
    )
    .await;
    assert_eq!(login.0, 200);
}

#[tokio::test]
async fn only_first_email_binding_sets_a_new_password() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let legacy = "a".repeat(6);
    let hash = bcrypt::hash(&legacy, 4).unwrap();
    for (id, address, replacement, first) in [
        (
            "b",
            "legacy@oidc-connect.invalid",
            "first@example.test",
            true,
        ),
        ("a", "a@example.test", "next@example.test", false),
    ] {
        sqlx::query("UPDATE users SET email=?,password_hash=? WHERE id=?")
            .bind(address)
            .bind(&hash)
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        let sign_in = request(
            &app,
            "login",
            Some(json!({"email":address,"password":legacy})),
            None,
        )
        .await;
        assert_eq!(sign_in.0, 200);
        let jwt = sign_in.1["data"]["access_token"].as_str();
        let code = store.issue_signup_code(replacement).await.unwrap();
        let bind = |password: &str| {
            api(
                &app,
                "POST",
                "user/account-bindings/email",
                Some(
                    json!({"email":replacement,"verify_code":code.for_delivery(),"password":password}),
                ),
                jwt,
            )
        };
        if first {
            assert_eq!(bind(&legacy).await.1["reason"], "PASSWORD_TOO_SHORT");
        }
        let password = if first {
            "一二三四五六七!"
        } else {
            &legacy
        };
        assert_eq!(bind(password).await.0, 200);
        let reentry = request(
            &app,
            "login",
            Some(json!({"email":replacement,"password":password})),
            None,
        )
        .await;
        assert_eq!(reentry.0, 200);
    }
}
