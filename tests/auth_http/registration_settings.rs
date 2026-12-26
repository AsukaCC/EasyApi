use super::*;

#[tokio::test]
async fn wechat_mp_credentials_survive_blank_edits_and_are_payment_only() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let save = |input| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(input),
            admin["access_token"].as_str(),
        )
    };
    let first = save(
        json!({"wechat_connect_mp_enabled":true, "wechat_connect_mp_app_id":" mp ","wechat_connect_mp_app_secret":"synthetic-only"}),
    )
    .await;
    assert_eq!(first.0, 200);
    assert_eq!(first.1["data"]["wechat_connect_mp_app_id"], "mp");
    assert!(
        first.1["data"]
            .get("wechat_connect_mp_app_secret")
            .is_none()
    );
    assert_eq!(
        save(json!({"wechat_connect_mp_app_secret":""})).await.1["data"]["wechat_connect_mp_app_secret_configured"],
        true
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert!(public["data"].get("wechat_oauth_mp_enabled").is_none());
    assert!(first.1["data"].get("wechat_connect_redirect_url").is_none());
    assert!(public["data"].get("wechat_connect_mp_app_id").is_none());
}

#[tokio::test]
async fn email_oauth_settings_separate_staff_fields_and_public_readiness() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let save = |input| {
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(input),
            admin["access_token"].as_str(),
        )
    };
    let public = || api(&app, "GET", "settings/public", None, None);
    let first = save(json!({"github_oauth_enabled":true,"github_oauth_client_id":" client ","google_oauth_enabled":false})).await;
    assert_eq!(first.0, 200);
    assert_eq!(first.1["data"]["github_oauth_enabled"], true);
    assert_eq!(first.1["data"]["github_oauth_client_id"], "client");
    assert_eq!(
        first.1["data"]["google_oauth_frontend_redirect_url"],
        "/auth/oauth/callback"
    );
    assert_eq!(public().await.1["data"]["github_oauth_enabled"], false);
    let updated = save(json!({"github_oauth_client_secret":"synthetic-only","github_oauth_redirect_url":" https://example.test/callback "})).await;
    assert_eq!(
        updated.1["data"]["github_oauth_client_secret_configured"],
        true
    );
    assert_eq!(
        updated.1["data"]["github_oauth_redirect_url"],
        "https://example.test/callback"
    );
    assert!(
        updated.1["data"]
            .get("github_oauth_client_secret")
            .is_none()
    );
    let blob: Vec<u8> = sqlx::query_scalar(
        "SELECT secret_envelope FROM email_oauth_settings WHERE provider='github'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(!blob.windows(14).any(|s| s == b"synthetic-only"));
    assert_eq!(save(json!({"github_oauth_client_secret":""})).await.0, 200);
    let visible = public().await.1;
    assert_eq!(visible["data"]["github_oauth_enabled"], true);
    assert_eq!(visible["data"]["google_oauth_enabled"], false);
    assert!(visible["data"].get("github_oauth_client_id").is_none());
    assert_eq!(save(json!({"github_oauth_enabled":false})).await.0, 200);
    assert_eq!(public().await.1["data"]["github_oauth_enabled"], false);
}

#[tokio::test]
async fn invitation_preview_preserves_code_and_never_consumes_it() {
    let (_dir, app, db) = fixture().await;
    let check = |code: &str| {
        request(
            &app,
            "validate-invitation-code",
            Some(json!({"code":code})),
            None,
        )
    };
    assert_eq!(
        check("").await.1["data"]["error_code"],
        "INVITATION_CODE_DISABLED"
    );
    sqlx::query("INSERT INTO wallet_recharge_policy(singleton,affiliate_enabled) VALUES(1,1) ON CONFLICT(singleton) DO UPDATE SET affiliate_enabled=1").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO affiliate_reward_settings VALUES('affiliate_rebate_rate','10')")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO registration_settings VALUES('invitation_code_enabled','true')")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(check("").await.0, 400);
    for (code, kind, status, expiry) in [
        ("Mixed", "invitation", "unused", None),
        ("Old", "invitation", "unused", Some(0)),
        ("Used", "invitation", "used", None),
        ("Cash", "balance", "unused", None),
    ] {
        sqlx::query("INSERT INTO redeem_codes(id,code,type,status,expires_us,created_us) VALUES(?,?,?,?,?,0)").bind(code).bind(code).bind(kind).bind(status).bind(expiry).execute(&db).await.unwrap();
    }
    for code in ["Mixed", "Mixed"] {
        assert_eq!(check(code).await.1["data"], json!({"valid":true}));
    }
    for code in ["mixed", " Mixed"] {
        assert_eq!(
            check(code).await.1["data"]["error_code"],
            "INVITATION_CODE_NOT_FOUND"
        );
    }
    for code in ["Old", "Used", "Cash"] {
        assert_eq!(
            check(code).await.1["data"]["error_code"],
            "INVITATION_CODE_INVALID"
        );
    }
    assert_eq!(check("Mixed").await.0, 200);
    assert_eq!(check("Mixed").await.0, 429);
    assert_eq!(
        request(
            &app,
            "validate-promo-code",
            Some(json!({"code":"Mixed"})),
            None
        )
        .await
        .0,
        200
    );
}

#[tokio::test]
async fn forgot_password_hides_recipient_status_and_requires_configured_url() {
    let (_dir, app, db) = fixture().await;
    let forgot = |email: &str| request(&app, "forgot-password", Some(json!({"email":email})), None);
    assert_eq!(forgot("missing@example.test").await.0, 500);
    sqlx::query("UPDATE panel_settings SET frontend_url='https://panel.example.test'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        forgot("missing@example.test").await.1["reason"],
        "PASSWORD_RESET_DISABLED"
    );
    sqlx::query("INSERT INTO registration_settings VALUES('email_verify_enabled','true'),('password_reset_enabled','true')").execute(&db).await.unwrap();
    sqlx::query("UPDATE users SET status='disabled' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let absent = forgot("missing@example.test").await;
    assert_eq!(absent.0, 200);
    assert_eq!(absent, forgot("b@example.test").await);
    assert_eq!(absent, forgot("a@example.test").await);
    assert_eq!(forgot("a@example.test").await.0, 429);
}

#[tokio::test]
async fn reset_password_consumes_latest_token_and_revokes_sessions() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let old_session = login_only(&app, "b").await;
    let reset = |token: &str| {
        request(
            &app,
            "reset-password",
            Some(
                json!({"email":"b@example.test","token":token,"new_password":"changed-fixture-password"}),
            ),
            None,
        )
    };
    assert_eq!(
        reset("invalid").await.1["reason"],
        "PASSWORD_RESET_DISABLED"
    );
    sqlx::query("INSERT INTO registration_settings(name,value) VALUES('password_reset_enabled','true'),('email_verify_enabled','true')").execute(&db).await.unwrap();
    let first = store
        .issue_password_reset_token("b", "b@example.test")
        .await
        .unwrap();
    let latest = store
        .issue_password_reset_token("b", "b@example.test")
        .await
        .unwrap();
    assert_eq!(reset(&first).await.1["reason"], "INVALID_RESET_TOKEN");
    let weak = request(
        &app,
        "reset-password",
        Some(
            json!({"email":"b@example.test","token":latest.as_str(),"new_password":"a".repeat(12)}),
        ),
        None,
    )
    .await;
    assert_eq!(weak.0, 400);
    assert_eq!(weak.1["reason"], "PASSWORD_TOO_WEAK");
    let (one, two) = tokio::join!(reset(&latest), reset(&latest));
    let mut statuses = [one.0, two.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 400]);
    assert_eq!(
        request(&app, "me", None, old_session["access_token"].as_str())
            .await
            .0,
        401
    );
    assert_eq!(
        request(
            &app,
            "login",
            Some(json!({"email":"b@example.test","password":"changed-fixture-password"})),
            None
        )
        .await
        .0,
        200
    );
}

#[tokio::test]
async fn signup_platform_limits_merge_by_window_and_snapshot_failure_keeps_account() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    sqlx::query(
        "INSERT INTO registration_settings(name,value) VALUES('default_platform_quotas',?)",
    )
    .bind(r#"{"anthropic":{"weekly":"archived"}}"#)
    .execute(&db)
    .await
    .unwrap();
    let (status,settings) = api(&app,"PUT","admin/settings",Some(json!({
        "default_platform_quotas":{"openai":{"daily":2.125,"weekly":7}},
        "auth_source_default_email_grant_on_signup":true,
        "auth_source_default_email_platform_quotas":{"openai":{"daily":null,"weekly":0,"monthly":30}}
    })), admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    assert_eq!(
        settings["data"]["default_platform_quotas"]
            .as_object()
            .unwrap()
            .len(),
        1
    );
    let register = |email: &str| {
        request(
            &app,
            "register",
            Some(json!({"email":email,"password":"fixture-signup-password"})),
            None,
        )
    };
    let preserved: String = sqlx::query_scalar(
        "SELECT value FROM registration_settings WHERE name='default_platform_quotas'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&preserved).unwrap()["anthropic"],
        json!({"weekly":"archived"})
    );
    let (status, user) = register("quota@example.test").await;
    assert_eq!(status, 200);
    let id = user["data"]["user"]["id"].as_str().unwrap();
    let row:(f64,f64,f64,i64) = sqlx::query_as("SELECT CAST(daily_limit_usd AS REAL),CAST(weekly_limit_usd AS REAL),CAST(monthly_limit_usd AS REAL),(SELECT count(*) FROM user_platform_quotas WHERE user_id=?1) FROM user_platform_quotas WHERE user_id=?1 AND platform='openai'").bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(row, (2.125, 0.0, 30.0, 1));
    sqlx::query("CREATE TRIGGER reject_quota BEFORE INSERT ON user_platform_quotas WHEN NEW.platform='openai' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    let (status, user) = register("quota-failure@example.test").await;
    assert_eq!(status, 200);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_platform_quotas WHERE user_id=?")
            .bind(user["data"]["user"]["id"].as_str().unwrap())
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn signup_subscriptions_keep_order_source_and_receipts() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let first = "00000000-0000-4000-8000-000000000011";
    let next = "00000000-0000-4000-8000-000000000012";
    for id in [first, next] {
        sqlx::query("INSERT INTO groups(id,name,platform,subscription_type) VALUES(?1,?1,'openai','subscription')").bind(id).execute(&db).await.unwrap();
    }
    let items: Vec<_> = ["bad-id", first, first, next]
        .into_iter()
        .map(|id| json!({"group_id":id,"validity_days":4}))
        .collect();
    sqlx::query("INSERT INTO auth_source_default_settings VALUES('auth_source_default_email_grant_on_signup','true'),('auth_source_default_email_subscriptions',?)").bind(json!(items).to_string()).execute(&db).await.unwrap();
    let (status, reply) = request(
        &app,
        "register",
        Some(json!({"email":"signup@example.test","password":"fixture-password"})),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let owner = reply["data"]["user"]["id"].as_str().unwrap();
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT outcome FROM default_subscription_jobs WHERE user_id=? ORDER BY ordinal",
    )
    .bind(owner)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(rows, ["missing_group", "direct", "reused", "pending"]);
    let receipts:Vec<(String,String,String)> = sqlx::query_as("SELECT source_id,status,notes FROM pending_subscriptions WHERE user_id=? AND source_type='auth_default' ORDER BY group_id").bind(owner).fetch_all(&db).await.unwrap();
    let notes = "auto assigned by signup defaults";
    assert_eq!(
        receipts,
        [
            (
                format!("{owner}:{first}:{notes}"),
                "ACTIVATED".into(),
                notes.into()
            ),
            (
                format!("{owner}:{next}:{notes}"),
                "PENDING".into(),
                notes.into()
            )
        ]
    );
}

#[tokio::test]
async fn signup_promo_normalizes_legacy_amount_in_new_records() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO promo_codes VALUES('promo','WELCOME','1.25',5,1,0,'active',NULL,NULL,0,0);",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, _) = request(
        &app,
        "register",
        Some(json!({"email":"legacy@example.test","password":"fixture-signup-password","promo_code":"WELCOME"})),
        None,
    ).await;
    assert_eq!(status, 200);
    let amounts: Vec<String> = sqlx::query_scalar(
        "SELECT original_amount FROM wallet_bonus_grants WHERE source_type='promo_code'
         UNION ALL SELECT remaining_amount FROM wallet_bonus_grants WHERE source_type='promo_code'
         UNION ALL SELECT amount FROM promo_wallet_credits
         UNION ALL SELECT bonus_amount FROM promo_code_usages
         UNION ALL SELECT bonus_balance FROM wallet_balances WHERE user_id IN (SELECT user_id FROM promo_code_usages)"
    ).fetch_all(&db).await.unwrap();
    assert_eq!(amounts, ["1.25000000"; 5]);
}

#[tokio::test]
async fn last_signup_promo_use_is_atomic_and_optional() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO promo_codes VALUES('promo','WELCOME','1.00000001',5,1,0,'active',NULL,'welcome bonus',0,0);")
        .execute(&db).await.unwrap();
    let register = |email: &str| {
        request(
            &app,
            "register",
            Some(
                json!({"email":email,"password":"fixture-signup-password","promo_code":" WELcome "}),
            ),
            None,
        )
    };
    let (first, second) = tokio::join!(
        register("first@example.test"),
        register("second@example.test")
    );
    assert_eq!((first.0, second.0), (200, 200));
    let mut balances = [
        first.1["data"]["user"]["bonus_balance"].as_f64().unwrap(),
        second.1["data"]["user"]["bonus_balance"].as_f64().unwrap(),
    ];
    balances.sort_by(f64::total_cmp);
    assert_eq!(balances, [0.0, 1.00000001]);
    sqlx::raw_sql("UPDATE promo_codes SET max_uses=0; CREATE TRIGGER reject_usage BEFORE INSERT ON promo_code_usages BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    let failed = register("third@example.test").await;
    assert_eq!(failed.0, 200);
    assert_eq!(
        failed.1["data"]["user"]["bonus_balance"].as_f64(),
        Some(0.0)
    );
    let counts:(i64,i64,i64,i64) = sqlx::query_as("SELECT used_count,(SELECT count(*) FROM promo_code_usages),(SELECT count(*) FROM wallet_bonus_grants WHERE source_type='promo_code'),(SELECT count(*) FROM promo_wallet_credits) FROM promo_codes").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (1, 1, 1, 1));
    sqlx::query("DELETE FROM promo_codes")
        .execute(&db)
        .await
        .unwrap();
    let history:(String,String,String) = sqlx::query_as("SELECT bonus_amount,source_id,notes FROM local_bonus_point_events WHERE source_type='promo_code'").fetch_one(&db).await.unwrap();
    assert_eq!(
        history,
        ("1.00000001".into(), "promo".into(), "welcome bonus".into())
    );
}

#[tokio::test]
async fn weak_password_does_not_consume_signup_code() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO registration_settings VALUES('email_verify_enabled','true')").execute(&db).await.unwrap();
    let email = "policy@example.test";
    let code = store.issue_signup_code(email).await.unwrap();
    let register = |password: &str| {
        request(
            &app,
            "register",
            Some(json!({"email":email,"password":password,"verify_code":code.for_delivery()})),
            None,
        )
    };
    assert_eq!(register("abcdefgh").await.1["reason"], "PASSWORD_TOO_WEAK");
    assert_eq!(register("一二三四五六七!").await.0, 200);
}

#[tokio::test]
async fn signup_with_email_code_starts_a_session_and_limits_attempts() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let email = "signup@example.test";
    let register = |code: &str| {
        request(
            &app,
            "register",
            Some(json!({"email":email,"password":"fixture-signup-password","verify_code":code})),
            None,
        )
    };
    assert_eq!(register("").await.1["reason"], "REGISTRATION_DISABLED");
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO registration_settings VALUES('email_verify_enabled','true')").execute(&db).await.unwrap();
    assert_eq!(register("").await.1["reason"], "EMAIL_VERIFY_REQUIRED");
    assert_eq!(register("invalid").await.1["reason"], "INVALID_VERIFY_CODE");
    let code = store.issue_signup_code(email).await.unwrap();
    let (status, reply) = register(code.for_delivery()).await;
    assert_eq!(status, 200);
    let data = &reply["data"];
    assert_eq!(data["user"]["email"], email);
    assert_eq!(data["token_type"], "Bearer");
    assert!(data["refresh_token"].is_string());
    assert_eq!(
        request(&app, "me", None, data["access_token"].as_str())
            .await
            .0,
        200
    );
    assert_eq!(
        register(code.for_delivery()).await.1["reason"],
        "INVALID_VERIFY_CODE"
    );
    assert_eq!(register("").await.0, 429);
    assert_ne!(
        request(
            &app,
            "send-verify-code",
            Some(json!({"email":"next@example.test"})),
            None
        )
        .await
        .0,
        429
    );
}

#[tokio::test]
async fn default_user_limits_are_admin_only_and_support_partial_saves() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let save = |value| api(&app, "PUT", path, Some(value), token);
    let (status, saved) = save(json!({"default_concurrency":11,"default_user_rpm_limit":37})).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["default_concurrency"], 11);
    assert_eq!(saved["data"]["default_user_rpm_limit"], 37);
    let (status, saved) = save(json!({"default_concurrency":0})).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["default_concurrency"], 1);
    assert_eq!(saved["data"]["default_user_rpm_limit"], 37);
    assert_eq!(save(json!({"default_user_rpm_limit":"5"})).await.0, 400);
    assert_eq!(
        save(json!({"default_user_rpm_limit":-1})).await.1["data"]["default_user_rpm_limit"],
        0
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert!(public["data"].get("default_concurrency").is_none());
    assert!(public["data"].get("default_user_rpm_limit").is_none());
}

#[tokio::test]
async fn smtp_connection_and_delivery_use_saved_configuration() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let path = "admin/settings/test-smtp";
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(json!({})),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let token = admin["access_token"].as_str();
    let (status, missing) = api(&app, "POST", path, Some(json!({})), token).await;
    assert_eq!(status, 400);
    assert_eq!(missing["message"], "SMTP host is required");
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let (reset_tx, reset_rx) = tokio::sync::oneshot::channel();
    let (notice_tx, notice_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut reset_tx = Some(reset_tx);
        let mut notice_tx = Some(notice_tx);
        for stage in 0..6 {
            let (stream, _) = listener.accept().await.unwrap();
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r).lines();
            w.write_all(b"220 test ready\r\n").await.unwrap();
            assert!(
                lines
                    .next_line()
                    .await
                    .unwrap()
                    .unwrap()
                    .starts_with("EHLO ")
            );
            w.write_all(b"250-test\r\n250 AUTH PLAIN\r\n")
                .await
                .unwrap();
            use base64::Engine;
            let expected = base64::engine::general_purpose::STANDARD.encode(b"\0tester\0fixture");
            assert!(lines.next_line().await.unwrap().unwrap() == format!("AUTH PLAIN {expected}"));
            w.write_all(b"235 accepted\r\n").await.unwrap();
            if stage > 0 {
                for (command, reply) in [
                    ("MAIL FROM:<sender@example.test>", "250 ok"),
                    (
                        if (3..=4).contains(&stage) {
                            "RCPT TO:<b+tag@example.test>"
                        } else {
                            "RCPT TO:<test@example.test>"
                        },
                        "250 ok",
                    ),
                    ("DATA", "354 continue"),
                ] {
                    assert!(
                        lines
                            .next_line()
                            .await
                            .unwrap()
                            .unwrap()
                            .starts_with(command)
                    );
                    w.write_all(format!("{reply}\r\n").as_bytes())
                        .await
                        .unwrap();
                }
                let mut message = String::new();
                while let Some(line) = lines.next_line().await.unwrap() {
                    if line == "." {
                        break;
                    }
                    message.push_str(&line);
                    message.push('\n');
                }
                if stage == 1 {
                    assert!(message.contains("Subject: [TestSite] Test Email"));
                    assert!(message.contains("Email Configuration Successful!"));
                } else if stage == 2 {
                    assert!(message.contains("Subject: Saved Chinese verification template"));
                    let decoded = message.replace("=\n", "");
                    assert!(decoded.as_bytes().windows(8).any(|s| s[0] == b'>'
                        && s[7] == b'<'
                        && s[1..7].iter().all(u8::is_ascii_digit)));
                } else if stage == 3 {
                    w.write_all(b"451 retry later\r\n").await.unwrap();
                    continue;
                } else if stage == 5 {
                    assert!(message.contains("Subject: Confirm notification address"));
                    let decoded = message.replace("=\n", "");
                    let code = decoded
                        .split("<p>")
                        .nth(1)
                        .unwrap()
                        .split("</p>")
                        .next()
                        .unwrap();
                    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
                    notice_tx.take().unwrap().send(code.to_owned()).unwrap();
                } else {
                    assert!(message.contains("Subject: [TestSite] Password reset request"));
                    let body = message.replace("=\n", "").replace("=3D", "=");
                    let link = body
                        .split("href=\"")
                        .nth(1)
                        .unwrap()
                        .split('"')
                        .next()
                        .unwrap()
                        .replace("&amp;", "&");
                    let url: axum::http::Uri = link.parse().unwrap();
                    assert_eq!(url.scheme_str(), Some("https"));
                    assert_eq!(url.host(), Some("panel.example.test"));
                    assert_eq!(url.path(), "/base/reset-password");
                    let axum::extract::Query(params) = axum::extract::Query::<
                        std::collections::HashMap<String, String>,
                    >::try_from_uri(&url)
                    .unwrap();
                    assert_eq!(params["email"], "b+tag@example.test");
                    reset_tx
                        .take()
                        .unwrap()
                        .send(params["token"].to_string())
                        .unwrap();
                }
                w.write_all(b"250 queued\r\n").await.unwrap();
            }
            assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("QUIT"));
        }
    });
    let saved=api(&app,"PUT","admin/settings",Some(json!({"smtp_host":"127.0.0.1","smtp_port":port,"smtp_username":"tester","smtp_password":"fixture","smtp_from_email":"sender@example.test","site_name":"TestSite"})),token).await;
    assert_eq!(saved.0, 200);
    let (status, result) = api(&app, "POST", path, Some(json!({})), token).await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["message"], "SMTP connection successful");
    let path = "admin/settings/send-test-email";
    assert_eq!(
        api(&app, "POST", path, Some(json!({"email":"bad"})), token)
            .await
            .0,
        400
    );
    let (status, result) = api(
        &app,
        "POST",
        path,
        Some(json!({"email":"test@example.test"})),
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["message"], "Test email sent successfully");
    let send_code =
        |email: &str| request(&app, "send-verify-code", Some(json!({"email":email})), None);
    assert_eq!(send_code("bad").await.0, 400);
    assert_eq!(
        send_code("test@example.test").await.1["reason"],
        "REGISTRATION_DISABLED"
    );
    let enabled = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"registration_enabled":true})),
        token,
    )
    .await;
    assert_eq!(enabled.0, 200);
    use sha2::{Digest, Sha256};
    let recipient_key = format!(
        "notification_email_locale:email:{}",
        hex::encode(Sha256::digest(b"test@example.test"))
    );
    sqlx::query("INSERT INTO notification_email_locales(name,value) VALUES(?, 'zh-CN')")
        .bind(recipient_key)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notification_email_templates(name,value) VALUES('notification_email_template:auth.verify_code:zh',?)")
        .bind(json!({"subject":"Saved Chinese verification template","html":"<p>{{verification_code}}</p>"}).to_string()).execute(&db).await.unwrap();
    assert_eq!(
        send_code("b@example.test").await.1["reason"],
        "EMAIL_EXISTS"
    );
    let (status, response) = send_code("test@example.test").await;
    assert_eq!(status, 200);
    assert_eq!(
        response["data"],
        json!({"message":"Verification code sent successfully","countdown":60})
    );
    assert_eq!(send_code("test@example.test").await.0, 200);
    assert_eq!(send_code("test@example.test").await.0, 429);
    sqlx::query("UPDATE users SET email='b+tag@example.test' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE panel_settings SET frontend_url='https://panel.example.test/base/'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT OR REPLACE INTO registration_settings(name,value) VALUES('email_verify_enabled','true'),('password_reset_enabled','true')").execute(&db).await.unwrap();
    let forgot = || {
        request(
            &app,
            "forgot-password",
            Some(json!({"email":"b+tag@example.test"})),
            None,
        )
    };
    let (one, two, three) = tokio::join!(forgot(), forgot(), forgot());
    assert_eq!((one.0, two.0, three.0), (200, 200, 200));
    let reset_token = tokio::time::timeout(std::time::Duration::from_secs(5), reset_rx)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE user_directory_profiles SET notice_emails=? WHERE user_id='a'")
        .bind(json!([{"email":"Test@example.test","disabled":true,"verified":false}]).to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notification_email_templates(name,value) VALUES('notification_email_template:notification_email.verify_code:zh',?)")
        .bind(json!({"subject":"Confirm notification address","html":"<p>{{verification_code}}</p>"}).to_string()).execute(&db).await.unwrap();
    let email = json!({"email":"test@example.test"});
    let send = "user/notify-email/send-code";
    assert_eq!(
        api(&app, "POST", send, Some(email.clone()), token).await.0,
        200
    );
    assert_eq!(
        api(&app, "POST", send, Some(email), token).await.1["reason"],
        "VERIFY_CODE_TOO_FREQUENT"
    );
    let confirmation = json!({"email":"test@example.test","code":notice_rx.await.unwrap()});
    let verify = "user/notify-email/verify";
    let (status, confirmed) = api(&app, "POST", verify, Some(confirmation.clone()), token).await;
    assert_eq!(status, 200);
    assert_eq!(
        confirmed["data"]["balance_notify_extra_emails"],
        json!([{"email":"Test@example.test","disabled":true,"verified":true}])
    );
    assert_eq!(
        api(&app, "POST", verify, Some(confirmation), token).await.1["reason"],
        "INVALID_VERIFY_CODE"
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM password_reset_deliveries WHERE user_id='b')",
        )
        .fetch_one(&db)
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(request(&app, "reset-password", Some(json!({"email":"b+tag@example.test","token":reset_token,"new_password":"fixture-password-changed"})), None).await.0,200);
}

#[tokio::test]
async fn smtp_form_preserves_password_and_existing_host_on_empty_submission() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let save = |body| api(&app, "PUT", "admin/settings", Some(body), token);
    let (status,saved)=save(json!({"smtp_host":" mail.example.test ","smtp_port":465,"smtp_use_tls":true,
        "smtp_from_email":" sender@example.test ","smtp_from_name":" Sender ","smtp_username":" user ","smtp_password":"fixture-only"})).await;
    assert_eq!(status, 200);
    let data = &saved["data"];
    assert_eq!(data["smtp_host"], "mail.example.test");
    assert_eq!(data["smtp_password_configured"], true);
    assert!(data.get("smtp_password").is_none());
    let before: Vec<u8> = sqlx::query_scalar("SELECT password_envelope FROM smtp_settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!before.windows(12).any(|s| s == b"fixture-only"));
    let (status, preserved) =
        save(json!({"smtp_host":" ","smtp_password":"","smtp_port":25,"smtp_use_tls":false})).await;
    assert_eq!(status, 200);
    assert_eq!(preserved["data"]["smtp_port"], 465);
    assert_eq!(preserved["data"]["smtp_use_tls"], true);
    let after: Vec<u8> = sqlx::query_scalar("SELECT password_envelope FROM smtp_settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(before, after);
    let (_, public) = api(&app, "GET", "settings/public", None, None).await;
    assert!(public["data"].get("smtp_host").is_none());
}

#[tokio::test]
async fn retired_backfill_routes_cannot_resume_old_runs_or_issue_credits() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us) VALUES('b','sample','a',1,1)").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO affiliate_reward_backfill_runs(id,status,preview_token,inviter_points,invitee_points,eligible_relations,created_us,updated_us) VALUES('old','pending','sample','2.00000000','1.00000000',1,1,1)").execute(&db).await.unwrap();
    let root = "admin/affiliates/reward-backfill";
    for (method, suffix, body) in [
        ("GET", "/preview", None),
        ("POST", "", Some(json!({"preview_token":"sample"}))),
        ("GET", "/old", None),
    ] {
        let (status, _) = api(&app, method, &format!("{root}{suffix}"), body, token).await;
        assert_eq!(status, 404);
    }
    let result: (String, i64, i64) = sqlx::query_as(
        "SELECT status, (SELECT count(*) FROM affiliate_wallet_credits),
          (SELECT binding_reward_version FROM user_affiliates WHERE user_id='b')
         FROM affiliate_reward_backfill_runs WHERE id='old'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(result, ("pending".into(), 0, 0));
}

#[tokio::test]
async fn affiliate_saves_only_current_rules_and_rejects_invalid_rewards_atomically() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let retired = [
        "affiliate_inviter_binding_reward_validity_days",
        "affiliate_invitee_binding_reward_validity_days",
        "affiliate_transfer_validity_days",
        "affiliate_rebate_duration_days",
        "affiliate_admin_recharge_enabled",
    ];
    let mut patch = json!({
        "affiliate_inviter_binding_reward_points":1.234567899,
        "affiliate_invitee_binding_reward_points":2,
        "affiliate_rebate_rate":10,
        "affiliate_rebate_per_invitee_cap":12.5,
        "affiliate_rebate_recipient":"invitee",
        "affiliate_rebate_freeze_hours":0,
    });
    for key in retired {
        patch[key] = if key.ends_with("enabled") {
            json!(false)
        } else {
            json!(4000)
        };
    }
    let (status, saved) = api(&app, "PUT", "admin/settings", Some(patch), token).await;
    assert_eq!(status, 200);
    let data = &saved["data"];
    assert_eq!(
        data["affiliate_inviter_binding_reward_points"].to_string(),
        "1.23456790"
    );
    assert_eq!(
        data["affiliate_invitee_binding_reward_points"].as_f64(),
        Some(2.0)
    );
    assert_eq!(data["affiliate_rebate_recipient"], "inviter");
    assert_eq!(data["affiliate_rebate_freeze_hours"], 168);
    assert!(retired.iter().all(|key| data.get(*key).is_none()));
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM affiliate_reward_settings WHERE name LIKE '%_days'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 0);
    for invalid in [json!(-1), json!(1_000_000_001)] {
        let (status, _) = api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({
                "affiliate_inviter_binding_reward_points":5,
                "affiliate_invitee_binding_reward_points":invalid,
                "affiliate_rebate_rate":75
            })),
            token,
        )
        .await;
        assert_eq!(status, 400);
    }
    let (_, after) = api(&app, "GET", "admin/settings", None, token).await;
    assert!(retired.iter().all(|key| after["data"].get(*key).is_none()));
    assert_eq!(
        after["data"]["affiliate_inviter_binding_reward_points"],
        data["affiliate_inviter_binding_reward_points"]
    );
    assert_eq!(
        after["data"]["affiliate_rebate_rate"],
        data["affiliate_rebate_rate"]
    );
}

#[tokio::test]
async fn optional_invitations_stay_available_without_changing_mandatory_registration_policy() {
    let (_dir, app, _db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    for (patch, configured) in [
        (
            json!({"affiliate_enabled":true,"affiliate_user_visible":true,"invitation_code_enabled":true}),
            false,
        ),
        (
            json!({"affiliate_rebate_rate":12.5,"affiliate_enabled":false}),
            true,
        ),
        (json!({"affiliate_user_visible":false}), true),
        (json!({"affiliate_rebate_rate":0}), false),
        (json!({"affiliate_inviter_binding_reward_points":1}), true),
        (
            json!({"affiliate_inviter_binding_reward_points":0,"affiliate_invitee_binding_reward_points":3}),
            true,
        ),
        (json!({"affiliate_invitee_binding_reward_points":0}), false),
    ] {
        let (status, saved) = api(&app, "PUT", "admin/settings", Some(patch), token).await;
        assert_eq!(status, 200);
        assert_eq!(saved["data"]["affiliate_enabled"], configured);
        assert_eq!(saved["data"]["affiliate_user_visible"], true);
        let (status, page) = api(&app, "GET", "settings/public", None, None).await;
        assert_eq!(status, 200);
        assert_eq!(page["data"]["affiliate_enabled"], true);
        assert_eq!(page["data"]["invitation_code_enabled"], configured);
    }
}

#[tokio::test]
async fn registration_policy_preserves_dependencies_and_rejects_invalid_suffixes() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let path = "admin/settings";
    let payload = json!({"registration_enabled":true,"email_verify_enabled":false,"password_reset_enabled":true,
        "invitation_code_enabled":true,"registration_email_domain_quota_enabled":true,
        "registration_email_suffix_whitelist":["Example.TEST"," @example.test ","*.Edu.TEST",""]});
    let (code, saved) = api(&app, "PUT", path, Some(payload), token).await;
    assert_eq!(code, 200);
    assert_eq!(saved["data"]["password_reset_enabled"], false);
    assert_eq!(saved["data"]["invitation_code_enabled"], false);
    assert_eq!(
        saved["data"]["registration_email_suffix_whitelist"],
        json!(["@example.test", "*.edu.test"])
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(json!({"email_verify_enabled":true})),
            token
        )
        .await
        .1["data"]["password_reset_enabled"],
        true
    );
    let (code,reply)=api(&app,"PUT",path,Some(json!({"registration_enabled":false,"registration_email_suffix_whitelist":["bad_domain"]})),token).await;
    assert_eq!(code, 400);
    assert_eq!(
        reply["reason"],
        "INVALID_REGISTRATION_EMAIL_SUFFIX_WHITELIST"
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert_eq!(public["data"]["registration_enabled"], true);
    assert_eq!(
        public["data"]["registration_email_suffix_whitelist"],
        saved["data"]["registration_email_suffix_whitelist"]
    );
}
