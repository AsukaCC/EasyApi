use super::{api, fixture, login, request};
use axum::Router;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use totp_rs::TOTP;

const PASSWORD: &str = "test-password-only";

#[tokio::test]
async fn audit_clear_needs_a_fresh_factor_and_commits_its_trace_atomically() {
    let (_dir, app, db) = fixture().await;
    let path = "admin/audit-logs/clear";
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let missing = api(&app, "POST", path, Some(json!({})), Some(jwt)).await;
    assert_eq!(missing.1["reason"], "TOTP_CODE_REQUIRED");
    let no_factor = api(
        &app,
        "POST",
        path,
        Some(json!({"totp_code":"000000"})),
        Some(jwt),
    )
    .await;
    assert_eq!(no_factor.1["reason"], "TOTP_NOT_SETUP");
    let otp = bind(&app, &db, jwt).await;
    sqlx::query("UPDATE totp_factors SET last_step=last_step-4")
        .execute(&db)
        .await
        .unwrap();
    let temp = challenge(&app, "a").await;
    let (_, signed) = request(
        &app,
        "login/2fa",
        Some(json!({"temp_token":temp,"totp_code":code(&otp,-1)})),
        None,
    )
    .await;
    let token = signed["data"]["access_token"].as_str();
    assert!(token.is_some());
    sqlx::query("UPDATE auth_sessions SET step_up_until=unixepoch()+900")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO audit_logs(id,created_us) VALUES('fixture-clear',1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(json!({"totp_code":"invalid"})),
            token
        )
        .await
        .0,
        400
    );
    let proof = Some(json!({"totp_code":code(&otp,0)}));
    sqlx::query("CREATE TRIGGER fixture_trace_failure BEFORE INSERT ON audit_logs BEGIN SELECT RAISE(ABORT,'test'); END")
        .execute(&db).await.unwrap();
    assert!(api(&app, "POST", path, proof.clone(), token).await.0 >= 500);
    let retained: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE id='fixture-clear'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(retained, 1);
    sqlx::query("DROP TRIGGER fixture_trace_failure")
        .execute(&db)
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        api(&app, "POST", path, proof.clone(), token),
        api(&app, "POST", path, proof.clone(), token)
    );
    let (ok, refused) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!((ok.0, refused.0), (200, 400));
    let cleared = ok.1;
    assert_eq!(cleared["data"]["deleted"], 1);
    assert_eq!(api(&app, "POST", path, proof, token).await.0, 400);
    let (_, page) = api(&app, "GET", "admin/audit-logs", None, token).await;
    assert_eq!(page["data"]["total"], 1);
    let event = &page["data"]["items"][0];
    assert_eq!(event["action"], "admin.audit_log.clear");
    assert_eq!(event["actor_user_id"], "a");
    assert_eq!(event["extra"]["deleted_rows"], 1);
    assert!(event.get("request_body").is_none());
}

pub(super) async fn bind(app: &Router, db: &SqlitePool, jwt: &str) -> TOTP {
    bind_at(app, db, jwt, 0).await
}

async fn bind_at(app: &Router, db: &SqlitePool, jwt: &str, offset: i64) -> TOTP {
    let (_, setup) = api(
        app,
        "POST",
        "user/totp/setup",
        Some(json!({"password":PASSWORD})),
        Some(jwt),
    )
    .await;
    assert_eq!(setup["data"]["countdown"], 300);
    let otp = TOTP::from_url(setup["data"]["qr_code_url"].as_str().unwrap()).unwrap();
    assert!(setup["data"]["secret"].as_str() == Some(&otp.get_secret_base32()));
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT sealed FROM totp_setups")
        .fetch_one(db)
        .await
        .unwrap();
    assert!(!sealed.windows(otp.secret.len()).any(|w| w == otp.secret));
    let token = &setup["data"]["setup_token"];
    let enable = Some(json!({"setup_token":token,"totp_code":code(&otp,offset)}));
    assert_eq!(
        api(app, "POST", "user/totp/enable", enable.clone(), None)
            .await
            .0,
        401
    );
    assert_eq!(
        api(app, "POST", "user/totp/enable", enable, Some(jwt))
            .await
            .0,
        200
    );
    assert_eq!(request(app, "me", None, Some(jwt)).await.0, 401);
    otp
}

#[tokio::test]
async fn restored_factor_still_works_but_pending_proofs_do_not() {
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let jwt = a["access_token"].as_str().unwrap();
    let otp = bind(&app, &db, jwt).await;
    let temp = challenge(&app, "a").await;
    assert_eq!(
        api(
            &app,
            "POST",
            "user/totp/setup",
            Some(json!({"password":PASSWORD})),
            b["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let file = dir.path().join("app.sqlite");
    let key = file.with_added_extension("session-key");
    let snap = dir.path().join("mfa.snapshot");
    let target = dir.path().join("recovered");
    easyapi::backup::snapshot(&file, &snap, &key).await.unwrap();
    easyapi::backup::restore(&snap, &target, &key)
        .await
        .unwrap();
    let path = target.join("easyapi.sqlite");
    let recovered = easyapi::router(
        easyapi::Store::open_with_key(&path, Some(&key))
            .await
            .unwrap(),
    );
    let pool = SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(path))
        .await
        .unwrap();
    assert_eq!(sqlx::query_as::<_,(i64,i64,i64)>("SELECT (SELECT count(*) FROM totp_setups),(SELECT count(*) FROM totp_logins),(SELECT count(*) FROM auth_sessions)").fetch_one(&pool).await.unwrap(),(0,0,0));
    assert_eq!(
        request(
            &recovered,
            "login/2fa",
            Some(json!({"temp_token":temp,"totp_code":code(&otp,1)})),
            None
        )
        .await
        .0,
        400
    );
    let new_temp = challenge(&recovered, "a").await;
    assert_eq!(
        request(
            &recovered,
            "login/2fa",
            Some(json!({"temp_token":new_temp,"totp_code":code(&otp,1)})),
            None
        )
        .await
        .0,
        200
    );
}
pub(super) fn code(otp: &TOTP, offset: i64) -> String {
    otp.generate((jsonwebtoken::get_current_timestamp() as i64 + 30 * offset) as u64)
}
fn invalid_code(otp: &TOTP) -> String {
    (0..100)
        .map(|n| format!("{n:06}"))
        .find(|v| (-3..=3).all(|d| code(otp, d) != *v))
        .unwrap()
}

async fn challenge(app: &Router, id: &str) -> Value {
    let (status, r) = request(
        app,
        "login",
        Some(json!({"email":format!("{id}@example.test"),"password":PASSWORD})),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(r["data"]["requires_2fa"], true);
    assert_eq!(
        r["data"]["user_email_masked"],
        format!("{id}***@example.test")
    );
    assert!(r["data"].get("access_token").is_none() && r["data"].get("refresh_token").is_none());
    r["data"]["temp_token"].clone()
}
#[tokio::test]
async fn factor_login_is_atomic_refreshable_and_scopes_step_up() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str().unwrap();
    let settings = "admin/settings";
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"step_up_enabled":true})),
            Some(jwt)
        )
        .await
        .1["reason"],
        "STEP_UP_ENABLE_REQUIRES_TOTP"
    );
    let otp = bind(&app, &db, jwt).await;
    // Simulate enough time passing for the enrollment code to be outside the skew window.
    sqlx::query("UPDATE totp_factors SET last_step=last_step-4")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET last_login_at=NULL WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    let temp = challenge(&app, "a").await;
    let proof = Some(json!({"temp_token":temp,"totp_code":code(&otp,0)}));
    sqlx::query("UPDATE wallet_balances SET recharge_balance='broken' WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(request(&app, "login/2fa", proof.clone(), None).await.0, 503);
    let stamp: Option<String> = sqlx::query_scalar("SELECT last_login_at FROM users WHERE id='a'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(stamp.is_none());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM auth_sessions WHERE user_id='a'")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("UPDATE wallet_balances SET recharge_balance='4.50000000' WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        request(&app, "login/2fa", proof.clone(), None),
        request(&app, "login/2fa", proof.clone(), None)
    );
    let (ok, no) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!((ok.0, no.0), (200, 400));
    let stamp: Option<String> = sqlx::query_scalar("SELECT last_login_at FROM users WHERE id='a'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(stamp.is_some());
    assert_eq!(
        ok.1["data"]["user"]["available_balance"].to_string(),
        "4.50000000"
    );
    let first = ok.1["data"]["access_token"].as_str();
    assert_eq!(request(&app, "me", None, first).await.0, 200);
    let refreshed = request(
        &app,
        "refresh",
        Some(json!({"refresh_token":ok.1["data"]["refresh_token"]})),
        None,
    )
    .await;
    assert_eq!(refreshed.0, 200);
    let first = refreshed.1["data"]["access_token"].as_str();
    let temp = challenge(&app, "a").await;
    let reused = json!({"temp_token":temp,"totp_code":proof.as_ref().unwrap()["totp_code"]});
    // Retrying a spent code must neither create another session nor lock out a fresh code.
    for _ in 0..5 {
        let (status, reply) = request(&app, "login/2fa", Some(reused.clone()), None).await;
        assert_eq!(status, 400);
        assert_eq!(reply["reason"], "TOTP_CODE_ALREADY_USED");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM totp_attempts WHERE user_id='a'")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let second = request(
        &app,
        "login/2fa",
        Some(json!({"temp_token":temp,"totp_code":code(&otp,1)})),
        None,
    )
    .await;
    assert_eq!(second.0, 200);
    let second = second.1["data"]["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"step_up_enabled":true})),
            first
        )
        .await
        .0,
        200
    );
    let _still_requires_2fa = challenge(&app, "a").await;
    let off = Some(json!({"step_up_enabled":false,"site_name":"gated"}));
    let exports = ["admin/accounts/data", "admin/proxies/data"];
    let uid = uuid::Uuid::now_v7().to_string();
    let edit = format!("admin/users/{uid}");
    sqlx::query("INSERT OR IGNORE INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'promote@example.test','unused','user')").bind(&uid).execute(&db).await.unwrap();
    let promote = || Some(json!({"role":"admin","notes":"verified"}));
    let create = || {
        Some(
            json!({"email":"operator-create@example.test","password":"synthetic-admin-only","role":"admin"}),
        )
    };
    assert_eq!(
        api(&app, "POST", "admin/users", create(), first).await.1["code"],
        "STEP_UP_REQUIRED"
    );
    assert_eq!(
        api(&app, "PUT", &edit, promote(), first).await.1["code"],
        "STEP_UP_REQUIRED"
    );
    for export in exports {
        assert_eq!(
            api(&app, "GET", export, None, first).await.1["code"],
            "STEP_UP_REQUIRED"
        );
    }
    assert_eq!(
        api(&app, "PUT", settings, off.clone(), first).await.1["code"],
        "STEP_UP_REQUIRED"
    );
    sqlx::query("UPDATE totp_factors SET last_step=last_step-4")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            "user/totp/step-up",
            Some(json!({"code":code(&otp,0)})),
            first
        )
        .await
        .1["data"],
        json!({"verified":true,"expires_in":900})
    );
    assert_eq!(
        api(&app, "PUT", settings, off.clone(), second).await.1["code"],
        "STEP_UP_REQUIRED"
    );
    for export in exports {
        assert_eq!(api(&app, "GET", export, None, first).await.0, 200);
    }
    assert_eq!(
        api(&app, "PUT", &edit, promote(), second).await.1["code"],
        "STEP_UP_REQUIRED"
    );
    assert_eq!(
        api(&app, "PUT", &edit, promote(), first).await.1["data"]["role"],
        "admin"
    );
    // Re-saving an existing admin's role does not constitute another promotion.
    assert_eq!(
        api(&app, "POST", "admin/users", create(), second).await.1["code"],
        "STEP_UP_REQUIRED"
    );
    let (s, new) = api(&app, "POST", "admin/users", create(), first).await;
    assert_eq!(s, 200, "{new}");
    assert_eq!(new["data"]["role"], "admin");
    let actor: String = sqlx::query_scalar(
        "SELECT actor_id FROM user_creation_audit WHERE user_id=? AND role='admin'",
    )
    .bind(new["data"]["id"].as_str().unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(actor, "a");
    assert_eq!(api(&app, "PUT", &edit, promote(), second).await.0, 200);
    for export in exports {
        assert_eq!(
            api(&app, "GET", export, None, second).await.1["code"],
            "STEP_UP_REQUIRED"
        );
    }
    assert_eq!(api(&app, "PUT", settings, off.clone(), first).await.0, 200);
    assert_eq!(
        api(
            &app,
            "PUT",
            settings,
            Some(json!({"step_up_enabled":true})),
            first
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE auth_sessions SET step_up_until=unixepoch()-1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "PUT", settings, off, first).await.0, 403);
    for export in exports {
        assert_eq!(
            api(&app, "GET", export, None, first).await.1["code"],
            "STEP_UP_REQUIRED"
        );
    }
}

#[tokio::test]
async fn setup_binding_expiry_lockout_and_login_revocation() {
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str().unwrap();
    let jwt = b["access_token"].as_str().unwrap();
    let tmp = api(
        &app,
        "POST",
        "user/totp/setup",
        Some(json!({"password":PASSWORD})),
        Some(jwt),
    )
    .await
    .1;
    let otp = TOTP::from_url(tmp["data"]["qr_code_url"].as_str().unwrap()).unwrap();
    let proof = Some(json!({"totp_code":code(&otp,0),"setup_token":tmp["data"]["setup_token"]}));
    let other = login(&app, "b").await;
    for wrong in [Some(admin), other["access_token"].as_str()] {
        assert_eq!(
            api(&app, "POST", "user/totp/enable", proof.clone(), wrong)
                .await
                .1["reason"],
            "TOTP_SETUP_EXPIRED"
        );
    }
    sqlx::query("UPDATE totp_setups SET expires=unixepoch()")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", "user/totp/enable", proof, Some(jwt))
            .await
            .1["reason"],
        "TOTP_SETUP_EXPIRED"
    );
    let otp = bind(&app, &db, jwt).await;
    let temp = challenge(&app, "b").await;
    let bad = invalid_code(&otp);
    for _ in 0..5 {
        assert_eq!(
            request(
                &app,
                "login/2fa",
                Some(json!({"temp_token":temp,"totp_code":bad})),
                None
            )
            .await
            .1["reason"],
            "TOTP_INVALID_CODE"
        );
    }
    let app = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let again = challenge(&app, "b").await;
    let proof = Some(json!({"temp_token":again,"totp_code":code(&otp,1)}));
    assert_eq!(request(&app, "login/2fa", proof.clone(), None).await.0, 429);
    sqlx::query("UPDATE totp_attempts SET expires=unixepoch()-1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE totp_logins SET expires=unixepoch()")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(request(&app, "login/2fa", proof, None).await.0, 400);
    for change in [
        "UPDATE users SET role='admin' WHERE id='b'",
        "UPDATE users SET status='disabled' WHERE id='b'",
        "UPDATE users SET deleted_at=CURRENT_TIMESTAMP WHERE id='b'",
    ] {
        let temp = challenge(&app, "b").await;
        sqlx::query(change).execute(&db).await.unwrap();
        assert_eq!(
            request(
                &app,
                "login/2fa",
                Some(json!({"temp_token":temp,"totp_code":code(&otp,1)})),
                None
            )
            .await
            .0,
            400
        );
        sqlx::query("UPDATE users SET role='user',status='active' WHERE id='b'")
            .execute(&db)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn email_verification_for_factor_changes_keeps_the_admin_password_requirement() {
    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let admin = admin["access_token"].as_str().unwrap();
    let member = member["access_token"].as_str();
    sqlx::query(
        "INSERT OR REPLACE INTO registration_settings VALUES('email_verify_enabled','true')",
    )
    .execute(&db)
    .await
    .unwrap();
    let method = "user/totp/verification-method";
    assert_eq!(
        api(&app, "GET", method, None, Some(admin)).await.1["data"]["method"],
        "password"
    );
    assert_eq!(
        api(&app, "GET", method, None, member).await.1["data"]["method"],
        "email"
    );

    let setup = "user/totp/setup";
    let refused = api(
        &app,
        "POST",
        setup,
        Some(json!({"password":PASSWORD})),
        member,
    )
    .await;
    assert_eq!(
        (refused.0, refused.1["reason"].as_str()),
        (400, Some("VERIFY_CODE_REQUIRED"))
    );
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let email = store.issue_signup_code("b@example.test").await.unwrap();
    let proof = Some(json!({"email_code":email.for_delivery()}));
    assert_eq!(
        api(&app, "POST", setup, proof.clone(), Some(admin)).await.1["reason"],
        "PASSWORD_REQUIRED"
    );
    let (status, response) = api(&app, "POST", setup, proof.clone(), member).await;
    assert_eq!(status, 200);
    assert_eq!(
        api(&app, "POST", setup, proof, member).await.1["reason"],
        "INVALID_VERIFY_CODE"
    );
    let otp = TOTP::from_url(response["data"]["qr_code_url"].as_str().unwrap()).unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            "user/totp/enable",
            Some(json!({
                "setup_token":response["data"]["setup_token"],"totp_code":code(&otp,-1)
            })),
            member
        )
        .await
        .0,
        200
    );
    let temp = challenge(&app, "b").await;
    let (status, signed) = request(
        &app,
        "login/2fa",
        Some(json!({"temp_token":temp,"totp_code":code(&otp,0)})),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let member = signed["data"]["access_token"].as_str();
    let email = store.issue_signup_code("b@example.test").await.unwrap();
    for body in [
        json!({"email_code":email.for_delivery()}),
        json!({"password":PASSWORD,"email_code":email.for_delivery()}),
        json!({"email_code":email.for_delivery(),"totp_code":code(&otp,1)}),
    ] {
        assert_eq!(api(&app, "POST", DISABLE, Some(body), member).await.0, 400);
    }
    let both = json!({"password":PASSWORD,"totp_code":code(&otp,1)});
    assert_eq!(api(&app, "POST", DISABLE, Some(both), member).await.0, 200);
    assert_eq!(request(&app, "me", None, member).await.0, 401);
}

const DISABLE: &str = "user/totp/disable";

#[tokio::test]
async fn disable_requires_both_current_password_and_unused_factor_for_each_role() {
    for id in ["a", "b"] {
        let (_dir, app, db) = fixture().await;
        let session = login(&app, id).await;
        let otp = bind_at(&app, &db, session["access_token"].as_str().unwrap(), -1).await;
        let temp = challenge(&app, id).await;
        let used = code(&otp, 0);
        let (status, signed) = request(
            &app,
            "login/2fa",
            Some(json!({"temp_token":temp,"totp_code":used})),
            None,
        )
        .await;
        assert_eq!(status, 200);
        let jwt = signed["data"]["access_token"].as_str();
        let fresh = code(&otp, 1);
        let disable = |body| api(&app, "POST", DISABLE, Some(body), jwt);
        for body in [
            json!({"password":PASSWORD}),
            json!({"totp_code":fresh}),
            json!({"password":"","totp_code":fresh}),
            json!({"password":PASSWORD,"totp_code":&fresh[..5]}),
            json!({"password":PASSWORD,"totp_code":format!("{}x", &fresh[..5])}),
        ] {
            assert_eq!(disable(body).await.0, 400);
        }
        assert_eq!(
            disable(json!({"password":format!("{PASSWORD} "),"totp_code":fresh}))
                .await
                .1["reason"],
            "PASSWORD_INCORRECT"
        );
        assert_eq!(
            disable(json!({"password":PASSWORD,"totp_code":used}))
                .await
                .1["reason"],
            "TOTP_CODE_ALREADY_USED"
        );
        let bad = invalid_code(&otp);
        assert_eq!(
            disable(json!({"password":PASSWORD,"totp_code":bad}))
                .await
                .1["reason"],
            "TOTP_INVALID_CODE"
        );
        assert_eq!(
            api(&app, "GET", "user/totp/status", None, jwt).await.1["data"]["enabled"],
            true
        );
        let both = json!({"password":PASSWORD,"totp_code":code(&otp,1)});
        let (one, two) = tokio::join!(disable(both.clone()), disable(both));
        let mut statuses = [one.0, two.0];
        statuses.sort();
        assert_eq!(statuses, [200, 401]);
        assert_eq!(request(&app, "me", None, jwt).await.0, 401);
        let after = login(&app, id).await;
        assert_eq!(
            api(
                &app,
                "GET",
                "user/totp/status",
                None,
                after["access_token"].as_str()
            )
            .await
            .1["data"]["enabled"],
            false
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM totp_factors WHERE user_id=?")
                .bind(id)
                .fetch_one(&db)
                .await
                .unwrap(),
            0
        );
    }
}
