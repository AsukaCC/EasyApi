use super::*;

#[tokio::test]
async fn support_ticket_settings_are_read_only_and_follow_payment_availability() {
    let (_dir, app, _db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let edit = json!({"support_tickets_enabled":true,"support_tickets_user_visible":false,"support_ticket_account_enabled":false,"support_ticket_refund_enabled":true});
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(edit.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let token = admin["access_token"].as_str();
    let (status, saved) = api(&app, "PUT", "admin/settings", Some(edit), token).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["support_tickets_enabled"], true);
    for patch in [
        json!({"support_tickets_user_visible":true}),
        json!({"support_tickets_enabled":false}),
    ] {
        assert_eq!(
            api(&app, "PUT", "admin/settings", Some(patch), token)
                .await
                .0,
            200
        );
        let (code, body) = api(&app, "GET", "settings/public", None, None).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["support_tickets_enabled"], true);
        assert_eq!(body["data"]["support_ticket_account_enabled"], true);
        assert_eq!(body["data"]["support_ticket_refund_enabled"], false);
    }
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn admin_retries_only_paid_orders_with_a_recoverable_status() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    for (status, paid, age, expected, reason) in [
        ("FAILED", false, 0, 400, "INVALID_STATUS"),
        ("REFUNDING", true, 0, 400, "INVALID_STATUS"),
        ("RECHARGING", true, 0, 409, "CONFLICT"),
        ("RECHARGING", true, 301, 200, ""),
    ] {
        let id = uuid::Uuid::now_v7().to_string();
        let doc = json!({"id":id,"user_id":owner,"out_trade_no":format!("sub2_{id}"),"status":status,
            "provider_key":"stripe","order_type":"balance","payment_type":"stripe","paid_at":paid.then_some(now),
            "updated_at":now-chrono::Duration::seconds(age),"amount":1,"pay_amount":1,"principal_amount":1,
            "base_points":1,"bonus_points":0,"credited_points":1,"__archive_v1":{"stripe_intent_form":"amount=100"}});
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &doc, 1, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let path = format!("admin/payment/orders/{id}/retry");
        let (code, body) = api(&app, "POST", &path, None, admin["access_token"].as_str()).await;
        assert_eq!(code, expected);
        if expected != 200 {
            assert_eq!(body["reason"], reason);
        }
        let credits: i64 =
            sqlx::query_scalar("SELECT count(*) FROM payment_recharge_credits WHERE order_id=?")
                .bind(&id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(credits, i64::from(expected == 200));
    }
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn confirmed_local_recharge_credits_once_when_result_page_retries() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let jwt = member["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000',bonus_balance='0.00000000',total_recharged='1.00000000' WHERE user_id=?").bind(&owner).execute(&db).await.unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let doc = json!({"id":id,"user_id":owner,"out_trade_no":"sub2_confirmed","provider_key":"stripe","payment_trade_no":"pi_synthetic","status":"PAID","paid_at":"2026-01-01T00:00:00Z","order_type":"balance","payment_type":"stripe","amount":12,"base_points":10,"bonus_points":2,"credited_points":12,"principal_amount":10,"pay_amount":10.25,"affiliate_rebate_points":0,"__archive_v1":{"stripe_intent_form":"amount=1025"}});
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let verify = || {
        api(
            &app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":"sub2_confirmed"})),
            jwt,
        )
    };
    sqlx::query("CREATE TRIGGER interrupt_bonus BEFORE INSERT ON payment_recharge_credits WHEN NEW.kind='bonus' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END").execute(&db).await.unwrap();
    assert_ne!(verify().await.0, 200);
    let remaining:(String,i64,i64)=sqlx::query_as("SELECT recharge_balance,(SELECT count(*) FROM payment_recharge_credits),(SELECT count(*) FROM wallet_bonus_grants WHERE source_id=?1) FROM wallet_balances WHERE user_id=?2")
        .bind(&id).bind(&owner).fetch_one(&db).await.unwrap();
    assert_eq!(remaining, ("1.00000000".into(), 0, 0));
    let state: String =
        sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(state, "FAILED");
    let retry = format!("admin/payment/orders/{id}/retry");
    assert_eq!(api(&app, "POST", &retry, None, jwt).await.0, 403);
    sqlx::query("DROP TRIGGER interrupt_bonus")
        .execute(&db)
        .await
        .unwrap();
    let admin_retry = || api(&app, "POST", &retry, None, admin["access_token"].as_str());
    let (a, b) = tokio::join!(admin_retry(), admin_retry());
    let (ok, duplicate) = if a.0 == 200 { (a, b) } else { (b, a) };
    assert_eq!(ok.0, 200);
    assert_eq!(ok.1["data"]["message"], "fulfillment retried");
    assert_eq!(duplicate.0, 400);
    assert_eq!(duplicate.1["reason"], "INVALID_STATUS");
    let (a, b) = tokio::join!(verify(), verify());
    for (s, r) in [a, b] {
        assert_eq!(s, 200);
        assert_eq!(r["data"]["status"], "COMPLETED");
        assert!(r["data"]["bonus_grant_id"].is_string());
    }
    let totals:(String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,total_recharged FROM wallet_balances WHERE user_id=?").bind(&owner).fetch_one(&db).await.unwrap();
    assert_eq!(
        totals,
        (
            "11.00000000".into(),
            "2.00000000".into(),
            "13.00000000".into()
        )
    );
    let entries: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payment_recharge_credits WHERE order_id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(entries, 2);
    let (status,settings)=api(&app,"PUT","admin/settings",Some(json!({"affiliate_rebate_rate":35,"affiliate_rebate_recipient":"invitee","affiliate_rebate_freeze_hours":0,
        "affiliate_rebate_duration_days":9999,"affiliate_rebate_per_invitee_cap":1.25})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    assert_eq!(settings["data"]["affiliate_rebate_recipient"], "inviter");
    assert_eq!(settings["data"]["affiliate_rebate_freeze_hours"], 168);
    assert!(
        settings["data"]
            .get("affiliate_rebate_duration_days")
            .is_none()
    );
    assert_eq!(
        settings["data"]["affiliate_rebate_rate"].as_f64(),
        Some(35.0)
    );
    sqlx::query("UPDATE wallet_recharge_policy SET affiliate_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,aff_rebate_rate_percent,created_us,updated_us)
        VALUES('a','inviter', '12.5',1,1) ON CONFLICT(user_id) DO UPDATE SET aff_rebate_rate_percent='12.5'").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,inviter_id,created_us,updated_us) VALUES(?,'invitee','a',unixepoch()*1000000,1)
        ON CONFLICT(user_id) DO UPDATE SET inviter_id='a',created_us=excluded.created_us").bind(&owner).execute(&db).await.unwrap();
    let mut second = doc;
    let second_id = uuid::Uuid::now_v7().to_string();
    second["id"] = json!(second_id);
    second["out_trade_no"] = "sub2_rebate".into();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &second, 2, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let verify = || {
        api(
            &app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":"sub2_rebate"})),
            jwt,
        )
    };
    let (a, b) = tokio::join!(verify(), verify());
    for (s, r) in [a, b] {
        assert_eq!(s, 200);
        assert_eq!(r["data"]["affiliate_rebate_points"].as_f64(), Some(1.25));
        assert_eq!(r["data"]["status"], "COMPLETED");
    }
    let accruals:Vec<(String,String,i64)>=sqlx::query_as("SELECT user_id,amount,frozen_until_us-created_us FROM user_affiliate_ledger WHERE source_order_id=? AND action='accrue'")
        .bind(second_id).fetch_all(&db).await.unwrap();
    assert_eq!(
        accruals,
        vec![("a".into(), "1.25000000".into(), 168 * 3_600_000_000)]
    );
    sqlx::query(
        "UPDATE user_affiliate_ledger SET reversed_amount='0.50000000' WHERE source_order_id=?",
    )
    .bind(second["id"].as_str())
    .execute(&db)
    .await
    .unwrap();
    for (trade, expected) in [("sub2_after_reversal", 0.5), ("sub2_after_deadline", 1.5)] {
        if trade == "sub2_after_deadline" {
            sqlx::query("UPDATE user_affiliates SET created_us=0 WHERE user_id=?")
                .bind(&owner)
                .execute(&db)
                .await
                .unwrap();
            let (s, _) = api(
                &app,
                "PUT",
                "admin/settings",
                Some(json!({"affiliate_rebate_per_invitee_cap":0})),
                admin["access_token"].as_str(),
            )
            .await;
            assert_eq!(s, 200);
        }
        second["id"] = json!(uuid::Uuid::now_v7());
        second["out_trade_no"] = trade.into();
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &second, 3, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (s, r) = api(
            &app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":trade})),
            jwt,
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(
            r["data"]["affiliate_rebate_points"].as_f64(),
            Some(expected)
        );
        assert_eq!(r["data"]["status"], "COMPLETED");
    }
    // The net for these orders is 2.75. A manual recharge can use only the
    // remaining 0.25 of a shared 3-point cap, even with a 12.5% custom rate.
    let admin_token = admin["access_token"].as_str();
    let (status, _) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"affiliate_rebate_per_invitee_cap":3})),
        admin_token,
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = api(
        &app,
        "POST",
        &format!("admin/users/{owner}/balance"),
        Some(json!({"balance_type":"recharge","operation":"add","balance":20})),
        admin_token,
    )
    .await;
    assert_eq!(status, 200);
    for order in ["asc", "desc"] {
        let path = format!("admin/affiliates/rebates?sort_by=pay_amount&sort_order={order}");
        let (status, records) = api(&app, "GET", &path, None, admin_token).await;
        assert_eq!(status, 200);
        let entries = records["data"]["items"].as_array().unwrap();
        assert_eq!(entries.len(), 4);
        assert!(
            entries[..3]
                .iter()
                .all(|item| item["pay_amount"].is_number())
        );
        assert!(entries[3]["order_id"].is_null() && entries[3]["pay_amount"].is_null());
        assert_eq!(entries[3]["payment_type"], "admin_recharge");
        assert_eq!(entries[3]["rebate_amount"].to_string(), "0.25000000");
    }
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"affiliate_rebate_per_invitee_cap":0})),
            admin_token,
        )
        .await
        .0,
        200
    );
    sqlx::raw_sql(r#"UPDATE installation SET native_dispatch=0;
        INSERT INTO legacy_usage_manifest VALUES(1,'fixture',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'fixture',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'fixture',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'fixture',0,0,0,0);
        INSERT INTO legacy_payment_config VALUES(1,'fixture','{"payment_enabled":"true"}','',0,1);
        INSERT INTO legacy_payment_access_policy VALUES(1,'fixture',0);
        UPDATE affiliate_reward_settings SET value='0' WHERE name='affiliate_rebate_duration_days';"#)
        .execute(&db).await.unwrap();
    let imported_order = uuid::Uuid::now_v7().to_string();
    second["id"] = json!(imported_order);
    second["out_trade_no"] = "sub2_candidate".into();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &second, 4, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let verify_candidate = || {
        api(
            &app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":"sub2_candidate"})),
            jwt,
        )
    };
    for source in [None, Some("other"), Some("fixture")] {
        if let Some(source) = source {
            sqlx::query("INSERT INTO affiliate_rebate_import VALUES(1,?,3,2,2) ON CONFLICT(singleton) DO UPDATE SET source_id=excluded.source_id")
                .bind(source).execute(&db).await.unwrap();
        }
        let (status, body) = verify_candidate().await;
        assert_eq!(status, 200);
        let ready = source == Some("fixture");
        assert_eq!(
            body["data"]["status"],
            if ready { "COMPLETED" } else { "PAID" }
        );
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM payment_recharge_credits WHERE order_id=?")
                .bind(&imported_order)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(count, if ready { 2 } else { 0 });
        if ready {
            assert_eq!(body["data"]["affiliate_rebate_points"].as_f64(), Some(1.5));
        }
    }
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn member_verification_checks_ownership_before_returning_order_details() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let member = login(&app, &owner).await;
    let admin = login(&app, "a").await;
    let jwt = member["access_token"].as_str();
    let admin = admin["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            admin
        )
        .await
        .0,
        200
    );
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let order = json!({"id":id,"user_id":owner,"out_trade_no":"sub2_owned","amount":3,"status":"COMPLETED","order_type":"balance","user_email":"synthetic@example.test"});
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &order, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let path = "payment/orders/verify";
    let form = Some(json!({"out_trade_no":" sub2_owned "}));
    assert_eq!(api(&app, "POST", path, form.clone(), None).await.0, 401);
    assert_eq!(api(&app, "POST", path, form.clone(), admin).await.0, 403);
    let (s, r) = api(&app, "POST", path, form, jwt).await;
    assert_eq!(s, 200);
    assert_eq!(r["data"]["id"], id);
    assert_eq!(r["data"]["user_id"], owner);
    assert!(r["data"].get("user_email").is_none());
    assert_eq!(r["data"]["status"], "COMPLETED");
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn anonymous_order_lookup_discloses_only_public_state_and_limits_requests() {
    let (dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let doc = json!({"id":uuid::Uuid::now_v7(),"user_id":uuid::Uuid::now_v7(),"status":"PARTIALLY_REFUNDED",
        "out_trade_no":"sub2_sample","amount":100,"order_type":"balance","created_at":"2026-01-01T00:00:00Z","expires_at":"2026-01-01T00:30:00Z"});
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let path = "payment/public/orders/verify";
    let request = json!({"out_trade_no":" sub2_sample "});
    let (s, body) = api(&app, "POST", path, Some(request.clone()), None).await;
    assert_eq!(s, 200);
    assert_eq!(
        body["data"],
        json!({"out_trade_no":"sub2_sample","status":"PARTIALLY_REFUNDED","paid":true,
        "created_at":doc["created_at"],"expires_at":doc["expires_at"]})
    );
    let (s, body) = api(
        &app,
        "POST",
        path,
        Some(json!({"out_trade_no":"a/b"})),
        None,
    )
    .await;
    assert_eq!(s, 400);
    assert_eq!(body["reason"], "INVALID_OUT_TRADE_NO");
    for _ in 2..20 {
        assert_eq!(
            api(
                &app,
                "POST",
                path,
                Some(json!({"out_trade_no":"missing"})),
                None
            )
            .await
            .0,
            404
        );
    }
    let (s, body) = api(&app, "POST", path, Some(request), None).await;
    assert_eq!(s, 429);
    assert_eq!(body["error"], "rate limit exceeded");
}

#[tokio::test]
async fn stripe_invalid_return_page_preserves_failed_order() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let jwt = member["access_token"].as_str();
    let admin = admin["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            admin
        )
        .await
        .0,
        200
    );
    let form = json!({"provider_key":"stripe","name":"Test","enabled":true,"config":{"secretKey":uuid::Uuid::now_v7().to_string()}});
    assert_eq!(
        api(&app, "POST", "admin/payment/providers", Some(form), admin)
            .await
            .0,
        201
    );
    let (s, body) = api(
        &app,
        "POST",
        "payment/orders",
        Some(json!({"amount":3,"payment_type":"stripe","return_url":"/payment/result"})),
        jwt,
    )
    .await;
    assert_eq!(s, 400);
    assert_eq!(body["reason"], "INVALID_RETURN_URL");
    let states: Vec<String> =
        sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE parent=?")
            .bind(&owner)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(states, ["FAILED"]);
}

#[tokio::test]
async fn legacy_payment_switches_cannot_publish_unconfigured_checkout() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let admin = admin["access_token"].as_str();
    let member = member["access_token"].as_str();
    let path = "admin/settings";
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let show = json!({"payment_enabled":true, "payment_user_visible":true});
    assert_eq!(
        api(&app, "PUT", path, Some(show.clone()), member).await.0,
        403
    );
    for patch in [
        show,
        json!({"payment_enabled":false}),
        json!({"payment_user_visible":true}),
    ] {
        let (status, saved) = api(&app, "PUT", path, Some(patch), admin).await;
        assert_eq!(status, 200);
        assert_eq!(saved["data"]["payment_enabled"], false);
        assert_eq!(saved["data"]["payment_user_visible"], false);
        assert_eq!(
            api(&app, "GET", "settings/public", None, None).await.1["data"]["payment_enabled"],
            false
        );
        assert_eq!(
            api(&app, "GET", "admin/payment/config", None, admin)
                .await
                .1["data"]["enabled"],
            false
        );
        assert_eq!(
            api(&app, "GET", "payment/config", None, member).await.0,
            404
        );
    }
}

#[tokio::test]
async fn easypay_popup_returns_a_signed_redirect_for_the_saved_order() {
    type Fields = std::collections::BTreeMap<String, String>;
    let paid = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let gateway=Router::new().route("/pay/api.php",axum::routing::post(|axum::extract::State(paid):axum::extract::State<std::sync::Arc<std::sync::atomic::AtomicBool>>,axum::extract::Query(query):axum::extract::Query<Fields>,axum::Form(body):axum::Form<Fields>|async move {
        assert!(query==body && body["act"]=="order" && body["pid"]=="merchant" && !body["key"].is_empty());
        let confirmed = paid.load(std::sync::atomic::Ordering::SeqCst);
        if !confirmed && body["out_trade_no"].starts_with("delayed_") {
            return (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({})));
        }
        let status=if confirmed && !body["out_trade_no"].starts_with("unpaid_") {"1"}else{"0"};
        (axum::http::StatusCode::OK,axum::Json(json!({"code":"1","data":{"status":status,"out_trade_no":body["out_trade_no"],"money":"3.00","trade_no":12345}})))
    })).with_state(paid.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/pay/mapi.php", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, gateway).await.unwrap() });
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let jwt = admin["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            jwt
        )
        .await
        .0,
        200
    );
    let key = uuid::Uuid::now_v7().to_string();
    let form = json!({"name":"Popup","provider_key":"easypay","enabled":true,"payment_mode":"popup","supported_types":["alipay"],
        "config":{"pid":"merchant","pkey":key,"apiBase":base,"notifyUrl":"https://panel.example.test/notify","returnUrl":"https://panel.example.test/result","cidAlipay":"fixture"}});
    assert_eq!(
        api(&app, "POST", "admin/payment/providers", Some(form), jwt)
            .await
            .0,
        201
    );
    let (code, body) = api(
        &app,
        "POST",
        "payment/orders",
        Some(json!({"amount":3,"payment_type":"alipay","is_mobile":true})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 200);
    let receipt = &body["data"];
    assert_eq!(receipt["status"], "PENDING");
    let url = reqwest::Url::parse(receipt["pay_url"].as_str().unwrap()).unwrap();
    assert_eq!(url.path(), "/pay/submit.php");
    let params: std::collections::BTreeMap<_, _> = url.query_pairs().collect();
    assert_eq!(
        params["out_trade_no"],
        receipt["out_trade_no"].as_str().unwrap()
    );
    assert_eq!(params["device"], "mobile");
    assert_eq!(params["cid"], "fixture");
    assert_eq!(params["money"], "3.00");
    assert_eq!(params["sign_type"], "MD5");
    assert!(!params.contains_key("clientip"));
    use md5::{Digest, Md5};
    let signed = format!(
        "cid=fixture&device=mobile&money=3.00&name={}&notify_url=https://panel.example.test/notify&out_trade_no={}&pid=merchant&return_url=https://panel.example.test/result&type=alipay{key}",
        params["name"], params["out_trade_no"]
    );
    assert!(params["sign"] == hex::encode(Md5::digest(signed.as_bytes())));
    assert!(!body.to_string().contains(&key));
    for _ in 0..2 {
        let (code, confirmed) = api(
            &app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":receipt["out_trade_no"]})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(confirmed["data"]["status"], "COMPLETED");
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payment_recharge_credits WHERE order_id=? AND kind='recharge'",
    )
    .bind(receipt["order_id"].as_str())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);
    for (is_paid, prefix, actor, expected) in [
        (
            true,
            "payment",
            member["access_token"].as_str(),
            "already_paid",
        ),
        (false, "admin/payment", jwt, "cancelled"),
    ] {
        paid.store(is_paid, std::sync::atomic::Ordering::SeqCst);
        let (code, new) = api(
            &app,
            "POST",
            "payment/orders",
            Some(json!({"amount":3,"payment_type":"alipay"})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 200);
        let id = new["data"]["order_id"].as_str().unwrap();
        let (code, result) = api(
            &app,
            "POST",
            &format!("{prefix}/orders/{id}/cancel"),
            None,
            actor,
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(result["data"]["message"], expected);
        let status: String =
            sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE id=?")
                .bind(id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(status, if is_paid { "COMPLETED" } else { "CANCELLED" });
        if !is_paid {
            assert_eq!(
                api(
                    &app,
                    "DELETE",
                    &format!("payment/orders/{id}"),
                    None,
                    member["access_token"].as_str()
                )
                .await
                .0,
                200
            );
            let recover: bool = sqlx::query_scalar(
                "SELECT recover_on_payment FROM payment_order_archives WHERE order_id=?",
            )
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
            assert!(recover);
            let external = new["data"]["out_trade_no"].as_str().unwrap();
            let fields = format!(
                "money=3.00&out_trade_no={external}&pid=merchant&trade_no=12345&trade_status=TRADE_SUCCESS"
            );
            let signature = hex::encode(Md5::digest(format!("{fields}{key}")));
            for (method, valid, upstream_paid, status, expected) in [
                ("POST", false, false, 400, "verify failed"),
                ("GET", true, false, 502, "confirm failed"),
                ("POST", true, true, 200, "success"),
                ("GET", true, true, 200, "success"),
            ] {
                paid.store(upstream_paid, std::sync::atomic::Ordering::SeqCst);
                let sign = if valid { signature.as_str() } else { "invalid" };
                let payload = format!("{fields}&sign={sign}&sign_type=MD5");
                let path = "/api/v1/payment/webhook/easypay";
                let req = if method == "GET" {
                    Request::get(format!("{path}?{payload}")).body(Body::empty())
                } else {
                    Request::post(path).body(Body::from(payload))
                }
                .unwrap();
                let res = app.clone().oneshot(req).await.unwrap();
                assert_eq!(res.status(), status);
                assert_eq!(
                    to_bytes(res.into_body(), 64).await.unwrap().as_ref(),
                    expected.as_bytes()
                );
                let credits: i64 = sqlx::query_scalar("SELECT count(*) FROM payment_recharge_credits WHERE order_id=? AND kind='recharge'")
                    .bind(id).fetch_one(&db).await.unwrap();
                assert_eq!(credits, i64::from(upstream_paid));
            }
        }
    }
    #[cfg(feature = "legacy-postgres")]
    imported_easypay_subscriptions(
        &_dir,
        &app,
        &db,
        &owner,
        &key,
        member["access_token"].as_str().unwrap(),
        jwt.unwrap(),
    )
    .await;
    #[cfg(feature = "legacy-postgres")]
    {
        // Earlier recovery scenarios already granted the first owner OpenAI
        // terms. The delayed mixed order needs an independent direct grant.
        let delayed = uuid::Uuid::now_v7().to_string();
        let hash = bcrypt::hash("test-password-only", 4).unwrap();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,?,'user')")
            .bind(&delayed)
            .bind(format!("{delayed}@example.test"))
            .bind(hash)
            .execute(&db)
            .await
            .unwrap();
        let second = login(&app, &delayed).await;
        expired_mixed_subscription(
            &_dir,
            &db,
            &app,
            &delayed,
            second["access_token"].as_str().unwrap(),
            &paid,
        )
        .await;
    }
    server.abort();
}

#[cfg(feature = "legacy-postgres")]
async fn imported_subscription_scope(db: &sqlx::SqlitePool, orders: i64, archived: i64) {
    sqlx::raw_sql(r#"UPDATE installation SET native_dispatch=0;
        INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'src',0,0,0,0);
        INSERT INTO legacy_stock_manifest VALUES(1,'src',0,0,0,0,0);
        INSERT INTO legacy_pending_manifest VALUES(1,'src',0,0,0,0,0);
        INSERT INTO legacy_reset_card_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO legacy_payment_config VALUES(1,'src','{"payment_enabled":"true"}','',0,1);
        INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('paid-group','Subscriptions','openai','subscription');"#)
        .execute(db).await.unwrap();
    sqlx::query("UPDATE legacy_payment_order_manifest SET orders=?,archived_orders=?")
        .bind(orders)
        .bind(archived)
        .execute(db)
        .await
        .unwrap();
    sqlx::query("UPDATE legacy_stock_manifest SET orders=?")
        .bind(orders)
        .execute(db)
        .await
        .unwrap();
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn imported_recharge_resumes_after_source_principal_and_skips_redeemed_vouchers() {
    use sha2::{Digest, Sha256};
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    imported_subscription_scope(&db, 2, 0).await;
    sqlx::raw_sql(
        "INSERT INTO legacy_wallet_history_manifest VALUES(1,'src',1,'10.00000000');
        INSERT INTO legacy_point_manifest VALUES(1,'src',1,1,'10.00000000','0.00000000');
        INSERT INTO affiliate_rebate_import VALUES(1,'src',0,0,1);",
    )
    .execute(&db)
    .await
    .unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    let voucher_order = uuid::Uuid::now_v7().to_string();
    let mut tx = db.begin().await.unwrap();
    for (id, redeemed) in [(&order, false), (&voucher_order, true)] {
        let mut doc = json!({"id":id,"user_id":owner,"status":"FAILED","order_type":"balance","payment_type":"card",
            "paid_at":"2026-01-01T00:00:00Z","base_points":10,"bonus_points":2,"credited_points":12,"amount":12,
            "pay_amount":3,"currency":"USD","affiliate_rebate_points":0,"recharge_code":format!("synthetic-{id}"),
            "__archive_v1":{"source":"src","inventory_status":"NONE","source_recharge_voucher":null}});
        if redeemed {
            for key in ["base_points", "bonus_points", "credited_points"] {
                doc[key] = 0.into();
            }
            doc["affiliate_rebate_points"] = 1.into();
            doc["__archive_v1"]["source_recharge_voucher"] =
                json!({"id":uuid::Uuid::now_v7(),"status":"used","owner_matches":true});
        }
        store
            .import_payment_history_record(&mut tx, "order", &doc, 1, None)
            .await
            .unwrap();
        sqlx::query("INSERT INTO legacy_order_inventory(id,inventory_status) VALUES(?,'NONE')")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    for action in ["AFFILIATE_REBATE_APPLIED", "RECHARGE_SUCCESS"] {
        let audit = json!({"id":uuid::Uuid::now_v7(),"order_id":voucher_order,"action":action,"operator":"system"});
        store
            .import_payment_history_record(&mut tx, "audit", &audit, 1, None)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO user_affiliate_ledger(id,user_id,action,amount,source_user_id,source_order_id,created_us,updated_us)
        VALUES(?,'a','accrue','1.00000000',?,?,1,1)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&owner).bind(&voucher_order).execute(&mut *tx).await.unwrap();
    let entry = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_wallet_history VALUES(?,?,'credit','10.00000000',?,'',1)")
        .bind(&entry)
        .bind(&owner)
        .bind(&order)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO legacy_point_details VALUES(?,'payment_order',1,'10.00000000','0.00000000',
        '0.00000000','10.00000000','0.00000000','0.00000000')",
    )
    .bind(&entry)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO legacy_wallet_idempotency VALUES(zeroblob(32),?)")
        .bind(&entry)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='10.00000000',bonus_balance='0.00000000',total_recharged='10.00000000' WHERE user_id=?")
        .bind(&owner).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let key = admin["access_token"].as_str();
    let path = format!("admin/payment/orders/{order}/retry");
    let retry = || api(&app, "POST", &path, None, key);
    let (code, result) = retry().await;
    assert_eq!(code, 409);
    assert_eq!(result["reason"], "RECHARGE_HISTORY_CONFLICT");
    let digest = Sha256::digest(format!("wallet-payment-base:{order}"));
    sqlx::query("UPDATE legacy_wallet_idempotency SET digest=? WHERE transaction_id=?")
        .bind(&digest[..])
        .bind(&entry)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER interrupt_imported_credit BEFORE UPDATE OF status ON payment_history_records WHEN NEW.status='COMPLETED' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END")
        .execute(&db).await.unwrap();
    assert_ne!(retry().await.0, 200);
    let pending:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM payment_recharge_credits),(SELECT count(*) FROM wallet_bonus_grants WHERE source_id=?)")
        .bind(&order).fetch_one(&db).await.unwrap();
    assert_eq!(pending, (0, 0));
    sqlx::query("DROP TRIGGER interrupt_imported_credit")
        .execute(&db)
        .await
        .unwrap();
    let (first, second) = tokio::join!(retry(), retry());
    assert!(matches!((first.0, second.0), (200, 400) | (400, 200)));
    let path = format!("admin/payment/orders/{voucher_order}/retry");
    assert_eq!(api(&app, "POST", &path, None, key).await.0, 200);
    let (audit_count, rebates): (i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM payment_history_records WHERE kind='audit' AND parent=?1),
        (SELECT count(*) FROM user_affiliate_ledger WHERE source_order_id=?1)",
    )
    .bind(&voucher_order)
    .fetch_one(&db)
    .await
    .unwrap();
    // Original rebate and success plus the operator's retry.
    assert_eq!((audit_count, rebates), (3, 1));
    let state:(String,String,String,i64,i64)=sqlx::query_as("SELECT recharge_balance,bonus_balance,total_recharged,
        (SELECT count(*) FROM payment_recharge_credits),(SELECT count(*) FROM wallet_bonus_grants WHERE source_id=?)
        FROM wallet_balances WHERE user_id=?")
        .bind(&order).bind(&owner).fetch_one(&db).await.unwrap();
    assert_eq!(
        state,
        (
            "10.00000000".into(),
            "2.00000000".into(),
            "12.00000000".into(),
            1,
            1
        )
    );
}

#[cfg(feature = "legacy-postgres")]
pub(super) async fn imported_cancelled_subscription(
    store: &easyapi::Store,
    db: &sqlx::SqlitePool,
    owner: &str,
    method: &str,
    snapshot: Value,
    deleted: Option<i64>,
) -> String {
    imported_subscription_scope(db, 1, i64::from(deleted.is_some())).await;
    let id = uuid::Uuid::now_v7().to_string();
    let doc = json!({"id":id,"user_id":owner,"status":"CANCELLED","payment_type":method,"order_type":"subscription","currency":"",
        "wallet_only":false,"wallet_recharge_amount":0,"wallet_bonus_amount":0,"wallet_amount":0,"out_trade_no":id,"pay_amount":3,"amount":3,
        "subscription_group_id":"paid-group","subscription_days":30,"subscription_reset_card_count":1,"subscription_reset_card_validity_days":7,
        "__archive_v1":{"source":"src","source_currency":"","wallet_hold_id":null,"inventory_status":"NONE","empty_provider_snapshot":snapshot.as_object().unwrap().is_empty(),"provider_snapshot":snapshot}});
    let mut tx = db.begin().await.unwrap();
    store
        .install_masked_provider_directory(&mut tx, "src", &[])
        .await
        .unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, deleted)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_order_inventory(id,inventory_status) VALUES(?,'NONE')")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

#[cfg(feature = "legacy-postgres")]
pub(super) async fn imported_pending_recharge(
    store: &easyapi::Store,
    db: &sqlx::SqlitePool,
    owner: &str,
    method: &str,
    currency: &str,
    snapshot: Value,
) -> String {
    let id = uuid::Uuid::now_v7().to_string();
    let doc = json!({"id":id,"user_id":owner,"status":"PENDING","order_type":"balance",
        "expires_at":"2020-01-01T00:00:00Z","payment_type":method,"provider_key":method,"payment_trade_no":id,"out_trade_no":id,
        "currency":currency,"wallet_only":false,"pay_amount":3,"amount":3,"base_points":3,
        "bonus_points":0,"credited_points":3,"affiliate_rebate_points":0,
        "__archive_v1":{"source":"src","inventory_status":"NONE","wallet_hold_id":null,
            "empty_provider_snapshot":snapshot.as_object().unwrap().is_empty(),"provider_snapshot":snapshot,"source_recharge_voucher":null}});
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO legacy_wallet_history_manifest VALUES(1,'src',0,'0.00000000') ON CONFLICT DO NOTHING;
        INSERT INTO legacy_point_manifest VALUES(1,'src',0,0,'0.00000000','0.00000000') ON CONFLICT DO NOTHING;
        INSERT INTO affiliate_rebate_import VALUES(1,'src',0,0,0) ON CONFLICT DO NOTHING;
        UPDATE legacy_payment_order_manifest SET orders=orders+1;
        UPDATE legacy_stock_manifest SET orders=orders+1;").execute(&mut *tx).await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_order_inventory(id,inventory_status) VALUES(?,'NONE')")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

#[cfg(feature = "legacy-postgres")]
pub(super) async fn assert_received_recharge(
    app: &Router,
    db: &sqlx::SqlitePool,
    jwt: Option<&str>,
    id: &str,
    trade: &str,
    amount: &str,
) {
    let (code, detail) = api(app, "GET", &format!("admin/payment/orders/{id}"), None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(detail["data"]["order"]["status"], "COMPLETED");
    assert_eq!(detail["data"]["order"]["payment_trade_no"], trade);
    let receipts: Vec<_> = detail["data"]["auditLogs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["action"] == "ORDER_PAID")
        .collect();
    assert_eq!(receipts.len(), 1);
    let receipt: Value = serde_json::from_str(receipts[0]["detail"].as_str().unwrap()).unwrap();
    assert_eq!(
        receipt["providerReportedAmount"]
            .as_number()
            .unwrap()
            .as_str()
            .parse::<bigdecimal::BigDecimal>()
            .unwrap(),
        amount.parse::<bigdecimal::BigDecimal>().unwrap()
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payment_recharge_credits WHERE order_id=? AND kind='recharge'",
    )
    .bind(id)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(count, 1);
}

#[cfg(feature = "legacy-postgres")]
pub(super) async fn assert_restored_subscription(
    app: &Router,
    db: &sqlx::SqlitePool,
    id: &str,
    jwt: Option<&str>,
    local_archive: bool,
) {
    let (code, detail) = api(app, "GET", &format!("admin/payment/orders/{id}"), None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(detail["data"]["order"]["status"], "COMPLETED");
    let logs = detail["data"]["auditLogs"].as_array().unwrap();
    for (event, count) in [
        ("ORDER_ARCHIVED", usize::from(local_archive)),
        ("ORDER_RECOVERED", 1),
        ("ORDER_PAID", 1),
        ("SUBSCRIPTION_SUCCESS", 1),
        ("RECHARGE_RETRY", 0),
    ] {
        assert_eq!(logs.iter().filter(|a| a["action"] == event).count(), count);
    }
    let effects: (i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM pending_subscriptions WHERE source_id=?1 AND status='ACTIVATED'),
        (SELECT count(*) FROM subscription_reset_cards WHERE source_id=?1),
        (SELECT count(*) FROM payment_recharge_credits WHERE order_id=?1)",
    )
    .bind(id)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(effects, (1, 1, 0));
}

#[cfg(feature = "legacy-postgres")]
async fn imported_easypay_subscriptions(
    dir: &tempfile::TempDir,
    app: &Router,
    db: &sqlx::SqlitePool,
    owner: &str,
    key: &str,
    member: &str,
    admin: &str,
) {
    use md5::{Digest, Md5};
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let instance: String = sqlx::query_scalar("SELECT id FROM managed_payment_providers")
        .fetch_one(db)
        .await
        .unwrap();
    imported_subscription_scope(db, 5, 0).await;
    for (source_currency, initial, use_query, cancel_unpaid) in [
        ("USD", "PENDING", false, false),
        ("CNY", "EXPIRED", false, false),
        ("", "CANCELLED", false, false),
        ("CNY", "PENDING", true, false),
        ("CNY", "PENDING", false, true),
    ] {
        let id = uuid::Uuid::now_v7().to_string();
        let external = if cancel_unpaid {
            format!("unpaid_{id}")
        } else {
            format!("sub2_{id}")
        };
        let doc = json!({"id":id,"user_id":owner,"out_trade_no":external,"status":initial,"updated_at":"2020-02-01T00:00:00Z","payment_type":"alipay",
            "order_type":"subscription","provider_key":"easypay","provider_instance_id":instance,"currency":"","wallet_amount":0,
            "wallet_only":false,"wallet_recharge_amount":0,"wallet_bonus_amount":0,"pay_amount":3,"amount":3,"subscription_group_id":"paid-group",
            "subscription_days":30,"subscription_reset_card_count":1,"subscription_reset_card_validity_days":7,
            "__archive_v1":{"source":"src","source_currency":source_currency,"wallet_hold_id":null,"inventory_status":"NONE","provider_snapshot":{"merchant_id":"merchant","provider_key":"easypay","provider_instance_id":instance}}});
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &doc, 1, None)
            .await
            .unwrap();
        sqlx::query("INSERT INTO legacy_order_inventory(id,inventory_status) VALUES(?,'NONE')")
            .bind(&id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        if use_query || cancel_unpaid {
            let (prefix, actor, expected) = if use_query {
                ("payment", member, "already_paid")
            } else {
                ("admin/payment", admin, "cancelled")
            };
            let (code, body) = api(
                app,
                "POST",
                &format!("{prefix}/orders/{id}/cancel"),
                None,
                Some(actor),
            )
            .await;
            assert_eq!(code, 200);
            assert_eq!(body["data"]["message"], expected);
            let cancelled: i64 =
                sqlx::query_scalar("SELECT count(*) FROM order_cancellations WHERE order_id=?")
                    .bind(&id)
                    .fetch_one(db)
                    .await
                    .unwrap();
            assert_eq!(cancelled, i64::from(cancel_unpaid));
            if cancel_unpaid {
                let (code, detail) = api(
                    app,
                    "GET",
                    &format!("admin/payment/orders/{id}"),
                    None,
                    Some(admin),
                )
                .await;
                assert_eq!(code, 200);
                assert_eq!(detail["data"]["order"]["status"], "CANCELLED");
                continue;
            }
        }
        for _ in 0..2 {
            if use_query {
                let (code, res) = api(
                    app,
                    "POST",
                    "payment/orders/verify",
                    Some(json!({"out_trade_no":external})),
                    Some(member),
                )
                .await;
                assert_eq!(code, 200);
                assert_eq!(res["data"]["status"], "COMPLETED");
                assert_eq!(res["data"]["currency"], "");
            } else {
                let fields = format!(
                    "money=3.00&out_trade_no={external}&pid=merchant&trade_no=12345&trade_status=TRADE_SUCCESS"
                );
                let sign = hex::encode(Md5::digest(format!("{fields}{key}")));
                let request = Request::post("/api/v1/payment/webhook/easypay")
                    .body(Body::from(format!("{fields}&sign={sign}")))
                    .unwrap();
                let response = app.clone().oneshot(request).await.unwrap();
                assert_eq!(
                    response.status(),
                    if source_currency == "USD" { 500 } else { 200 }
                );
            }
        }
        let (code, detail) = api(
            app,
            "GET",
            &format!("admin/payment/orders/{id}"),
            None,
            Some(admin),
        )
        .await;
        assert_eq!(code, 200);
        let success = source_currency != "USD" && initial != "EXPIRED";
        assert_eq!(
            detail["data"]["order"]["status"],
            if success { "COMPLETED" } else { initial }
        );
        let logs = detail["data"]["auditLogs"].as_array().unwrap();
        for (action, count) in [
            ("ORDER_PAID", usize::from(success)),
            ("SUBSCRIPTION_SUCCESS", usize::from(success)),
            ("RECHARGE_RETRY", 0),
            ("ORDER_RECOVERED", usize::from(initial == "CANCELLED")),
            (
                "PAYMENT_AFTER_EXPIRY",
                if initial == "EXPIRED" { 2 } else { 0 },
            ),
        ] {
            assert_eq!(
                logs.iter().filter(|item| item["action"] == action).count(),
                count
            );
        }
        let grant:Option<String>=sqlx::query_scalar("SELECT status FROM pending_subscriptions WHERE source_type='payment_order' AND source_id=?").bind(&id).fetch_optional(db).await.unwrap();
        assert_eq!(
            grant.as_deref(),
            if use_query {
                Some("PENDING")
            } else if success {
                Some("ACTIVATED")
            } else {
                None
            }
        );
    }
    let balance = imported_pending_recharge(
        &store,
        db,
        owner,
        "alipay",
        "CNY",
        json!({"provider_instance_id":instance,"merchant_id":"merchant"}),
    )
    .await;
    let (code, reply) = api(
        app,
        "POST",
        &format!("payment/orders/{balance}/cancel"),
        None,
        Some(member),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(reply["data"]["message"], "already_paid");
    assert_received_recharge(app, db, Some(admin), &balance, "12345", "3").await;
}

#[tokio::test]
async fn enabling_easypay_publishes_only_member_method_data() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let secret = uuid::Uuid::now_v7().to_string();
    let mut form = json!({"name":"EasyPay","provider_key":"easypay","enabled":true,"supported_types":["alipay","localpay"],
        "limits":r#"{"localpay":{"singleMin":3}}"#,
        "config":{"pid":"merchant","apiBase":"https://gateway.example.test","notifyUrl":"https://panel.example.test/notice",
        "returnUrl":"https://panel.example.test/result","customMethods":r#"[{"type":"localpay","upstreamType":"sample","displayName":"Local Pay"}]"#}});
    let providers = "admin/payment/providers";
    assert_eq!(
        api(&app, "POST", providers, Some(form.clone()), jwt)
            .await
            .0,
        500
    );
    assert_eq!(
        api(&app, "GET", providers, None, jwt).await.1["data"],
        json!([])
    );
    form["config"]["pkey"] = json!(secret);
    let (code, saved) = api(&app, "POST", providers, Some(form), jwt).await;
    assert_eq!(code, 201);
    assert!(!saved.to_string().contains(&secret));
    let item = format!("{providers}/{}", saved["data"]["id"].as_str().unwrap());
    for enabled in [true, false, true] {
        assert_eq!(
            api(
                &app,
                "PUT",
                &item,
                Some(json!({"enabled":enabled,"config":{"pkey":""}})),
                jwt
            )
            .await
            .0,
            200
        );
        let (code, checkout) = api(&app, "GET", "payment/checkout-info", None, jwt).await;
        assert_eq!(code, 200);
        assert!(!checkout.to_string().contains(&secret));
        let method = &checkout["data"]["methods"]["localpay"];
        if enabled {
            assert_eq!(method["display_name"], "Local Pay");
            assert_eq!(method["single_min"].as_f64(), Some(3.0));
        } else {
            assert!(method.is_null());
        }
        assert_eq!(checkout["data"]["stripe_publishable_key"], "");
    }
    assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    assert!(
        api(&app, "GET", "payment/checkout-info", None, jwt).await.1["data"]["methods"]["localpay"]
            .is_null()
    );
}

#[tokio::test]
async fn alipay_signed_notifications_settle_a_member_recharge_once() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use rsa::{
        Pkcs1v15Sign, RsaPrivateKey,
        pkcs8::{EncodePrivateKey, EncodePublicKey},
    };
    use sha2::{Digest, Sha256};
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            jwt
        )
        .await
        .0,
        200
    );
    let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let config = json!({"appId":"fixture","privateKey":STANDARD.encode(key.to_pkcs8_der().unwrap().as_bytes()),"publicKey":STANDARD.encode(key.to_public_key().to_public_key_der().unwrap().as_bytes())});
    assert_eq!(api(&app,"POST","admin/payment/providers",Some(json!({"name":"Official","provider_key":"alipay","enabled":true,"supported_types":["alipay"],"payment_mode":"redirect","config":config})),jwt).await.0,201);
    let (status, body) = api(
        &app,
        "POST",
        "payment/orders",
        Some(json!({"amount":3,"payment_type":"alipay","is_mobile":false})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let trade = body["data"]["out_trade_no"].as_str().unwrap();
    let id = body["data"]["order_id"].as_str().unwrap();
    let notify = async |trade: &str, app_id: &str, valid: bool| {
        let fields = [
            ("app_id", app_id),
            ("out_trade_no", trade),
            ("total_amount", "3.00"),
            ("trade_no", "channel-trade"),
            ("trade_status", "TRADE_SUCCESS"),
        ];
        let canonical = fields
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");
        let sign = STANDARD.encode(
            key.sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(canonical))
                .unwrap(),
        );
        let payload = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .append_pair("sign", if valid { &sign } else { "invalid" })
            .append_pair("sign_type", "RSA2")
            .finish();
        app.clone()
            .oneshot(
                Request::post("/api/v1/payment/webhook/alipay")
                    .body(Body::from(payload))
                    .unwrap(),
            )
            .await
            .unwrap()
    };
    for (app_id, valid, expected_status, expected_body, credits) in [
        ("fixture", false, 400, "verify failed", 0),
        ("other", true, 500, "handle failed", 0),
        ("fixture", true, 200, "success", 1),
        ("fixture", true, 200, "success", 1),
    ] {
        let reply = notify(trade, app_id, valid).await;
        assert_eq!(reply.status(), expected_status);
        assert_eq!(
            to_bytes(reply.into_body(), 64).await.unwrap().as_ref(),
            expected_body.as_bytes()
        );
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM payment_recharge_credits WHERE order_id=? AND kind='recharge'",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(count, credits);
        let state: String =
            sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE id=?")
                .bind(id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(state, if credits == 0 { "PENDING" } else { "COMPLETED" });
    }
    #[cfg(feature = "legacy-postgres")]
    {
        let store = easyapi::Store::open(&_dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let id =
            imported_cancelled_subscription(&store, &db, &owner, "alipay", json!({}), Some(100))
                .await;
        assert_eq!(notify(&id, "fixture", false).await.status(), 400);
        assert_eq!(
            api(
                &app,
                "GET",
                &format!("admin/payment/orders/{id}"),
                None,
                jwt
            )
            .await
            .0,
            404
        );
        sqlx::query("CREATE TRIGGER reject_paid BEFORE UPDATE OF status ON payment_history_records WHEN NEW.status='PAID' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END").execute(&db).await.unwrap();
        assert_eq!(notify(&id, "fixture", true).await.status(), 500);
        let deleted: i64 = sqlx::query_scalar(
            "SELECT deleted_us FROM payment_history_records WHERE id=? AND kind='order'",
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(deleted, 100);
        sqlx::query("DROP TRIGGER reject_paid")
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER reject_grant BEFORE UPDATE OF status ON payment_history_records WHEN NEW.status='COMPLETED' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END").execute(&db).await.unwrap();
        assert_eq!(notify(&id, "fixture", true).await.status(), 500);
        assert_eq!(
            api(
                &app,
                "GET",
                &format!("admin/payment/orders/{id}"),
                None,
                jwt
            )
            .await
            .1["data"]["order"]["status"],
            "PAID"
        );
        sqlx::query("DROP TRIGGER reject_grant")
            .execute(&db)
            .await
            .unwrap();
        let (code, order) = api(
            &app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":id})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(order["data"]["status"], "COMPLETED");
        assert_eq!(notify(&id, "fixture", true).await.status(), 200);
        assert_restored_subscription(&app, &db, &id, jwt, false).await;
        let balance =
            imported_pending_recharge(&store, &db, &owner, "alipay", "CNY", json!({})).await;
        for _ in 0..2 {
            assert_eq!(notify(&balance, "fixture", true).await.status(), 200);
        }
        assert_received_recharge(&app, &db, jwt, &balance, "channel-trade", "3").await;
    }
}

#[tokio::test]
#[cfg(feature = "legacy-postgres")]
async fn wxpay_notification_recovers_archived_order_once() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    use rsa::{
        Pkcs1v15Sign, RsaPrivateKey,
        pkcs8::{EncodePrivateKey, EncodePublicKey},
    };
    use sha2::{Digest, Sha256};
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let v3 = uuid::Uuid::now_v7().simple().to_string();
    let cfg = json!({"appId":"app","mchId":"merchant","certSerial":"serial","publicKeyId":"wxpub","apiV3Key":v3,"privateKey":STANDARD.encode(key.to_pkcs8_der().unwrap().as_bytes()),"publicKey":STANDARD.encode(key.to_public_key().to_public_key_der().unwrap().as_bytes())});
    let (status,created)=api(&app,"POST","admin/payment/providers",Some(json!({"provider_key":"wxpay","name":"WX","enabled":true,"supported_types":["wxpay"],"config":cfg})),jwt).await;
    assert_eq!(status, 201);
    let instance = &created["data"]["id"];
    let id = uuid::Uuid::now_v7().to_string();
    let order = json!({"id":id,"user_id":owner,"status":"CANCELLED","payment_type":"wxpay","order_type":"balance","currency":"CNY","provider_key":"wxpay","provider_instance_id":instance,"wallet_only":false,"out_trade_no":"site","payment_trade_no":"site","amount":3,"pay_amount":3,"base_points":3,"bonus_points":0,"credited_points":3,"principal_amount":3,
        "__archive_v1":{"provider_snapshot":{"provider_key":"wxpay","provider_instance_id":instance,"merchant_id":"merchant","merchant_app_id":"app","currency":"CNY"}}});
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &order, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/payment/orders/{id}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    let notify = async |order: &str, valid: bool| {
        let mut ciphertext=serde_json::to_vec(&json!({"out_trade_no":order,"trade_state":"SUCCESS","transaction_id":"channel","appid":"app","mchid":"merchant","amount":{"total":300,"currency":"CNY"}})).unwrap();
        let aead = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, v3.as_bytes()).unwrap());
        let nonce = uuid::Uuid::now_v7().simple().to_string();
        let nonce = &nonce[20..];
        aead.seal_in_place_append_tag(
            Nonce::try_assume_unique_for_key(nonce.as_bytes()).unwrap(),
            Aad::from(b"transaction"),
            &mut ciphertext,
        )
        .unwrap();
        let body=json!({"event_type":"TRANSACTION.SUCCESS","resource":{"algorithm":"AEAD_AES_256_GCM","nonce":nonce,"associated_data":"transaction","ciphertext":STANDARD.encode(ciphertext)}}).to_string();
        let stamp = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
            .timestamp()
            .to_string();
        let sig = STANDARD.encode(
            key.sign(
                Pkcs1v15Sign::new::<Sha256>(),
                &Sha256::digest(format!("{stamp}\nnonce\n{body}\n")),
            )
            .unwrap(),
        );
        let req = Request::post("/api/v1/payment/webhook/wxpay")
            .header("Wechatpay-Timestamp", &stamp)
            .header("Wechatpay-Nonce", "nonce")
            .header("Wechatpay-Serial", "wxpub")
            .header(
                "Wechatpay-Signature",
                if valid { sig.as_str() } else { "invalid" },
            )
            .body(Body::from(body.clone()))
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    for (valid, status, credits) in [(false, 400, 0), (true, 200, 1), (true, 200, 1)] {
        let res = notify("site", valid).await;
        assert_eq!(res.status(), status);
        if status == 200 {
            let ack: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 512).await.unwrap()).unwrap();
            assert_eq!(ack, json!({"code":"SUCCESS","message":"成功"}));
        }
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM payment_recharge_credits WHERE order_id=? AND kind='recharge'"
            )
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap(),
            credits
        );
    }
    let id = imported_cancelled_subscription(
        &store,
        &db,
        &owner,
        "wxpay",
        order["__archive_v1"]["provider_snapshot"].clone(),
        None,
    )
    .await;
    let path = format!("admin/payment/orders/{id}");
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 200);
    assert_eq!(notify(&id, false).await.status(), 400);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    let (first, second) = tokio::join!(notify(&id, true), notify(&id, true));
    assert_eq!(
        (first.status().as_u16(), second.status().as_u16()),
        (200, 200)
    );
    assert_restored_subscription(&app, &db, &id, jwt, true).await;
    let balance = imported_pending_recharge(
        &store,
        &db,
        &owner,
        "wxpay",
        "CNY",
        json!({"provider_instance_id":instance,"merchant_id":"merchant"}),
    )
    .await;
    let (a, b) = tokio::join!(notify(&balance, true), notify(&balance, true));
    assert_eq!((a.status().as_u16(), b.status().as_u16()), (200, 200));
    assert_received_recharge(&app, &db, jwt, &balance, "channel", "3").await;
}

#[tokio::test]
async fn wxpay_activation_checks_key_material_and_exposes_only_method_limits() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use rsa::{
        RsaPrivateKey,
        pkcs8::{EncodePrivateKey, EncodePublicKey},
    };
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let path = "admin/payment/providers";
    let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let private = STANDARD.encode(key.to_pkcs8_der().unwrap().as_bytes());
    let public = key
        .to_public_key()
        .to_public_key_pem(rsa::pkcs8::LineEnding::LF)
        .unwrap();
    let v3 = uuid::Uuid::now_v7().simple().to_string();
    let mut form = json!({"provider_key":"wxpay","name":"Official WeChat","enabled":true,"supported_types":["wxpay"],"limits":r#"{"wxpay":{"singleMin":5}}"#,
        "config":{"appId":"app","mchId":"merchant","privateKey":private,"apiV3Key":v3,"certSerial":"serial","publicKey":public,"publicKeyId":"key-id"}});
    for (field, value, reason) in [
        ("mchId", "", "WXPAY_CONFIG_MISSING_KEY"),
        ("apiV3Key", "短", "WXPAY_CONFIG_INVALID_KEY_LENGTH"),
        ("privateKey", "invalid", "WXPAY_CONFIG_INVALID_KEY"),
        ("publicKey", "invalid", "WXPAY_CONFIG_INVALID_KEY"),
    ] {
        let mut invalid = form.clone();
        invalid["config"][field] = value.into();
        let (status, err) = api(&app, "POST", path, Some(invalid), jwt).await;
        assert_eq!(status, 400);
        assert_eq!(err["reason"], reason);
        assert_eq!(err["metadata"]["key"], field);
    }
    let (status, created) = api(&app, "POST", path, Some(form.take()), jwt).await;
    assert_eq!(status, 201);
    let item = format!("{path}/{}", created["data"]["id"].as_str().unwrap());
    for enabled in [true, false, true] {
        let (status, updated) = api(
            &app,
            "PUT",
            &item,
            Some(
                json!({"enabled":enabled,"config":{"apiV3Key":"","privateKey":"","publicKey":""}}),
            ),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let (status, checkout) = api(&app, "GET", "payment/checkout-info", None, jwt).await;
        assert_eq!(status, 200);
        let method = &checkout["data"]["methods"]["wxpay"];
        if enabled {
            assert_eq!(method["single_min"].as_f64(), Some(5.0));
        } else {
            assert!(method.is_null());
        }
        for response in [&created, &updated, &checkout] {
            let text = response.to_string();
            assert!(
                !text.contains(&v3)
                    && !text.contains(&private)
                    && !text.contains(public.lines().nth(1).unwrap())
            );
        }
    }
}

#[tokio::test]
#[cfg(feature = "legacy-postgres")]
async fn airwallex_signed_webhook_recovers_archived_order_once() {
    use hmac::{Hmac, Mac};
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let secret = uuid::Uuid::now_v7().to_string();
    let cfg = json!({"clientId":"client","apiKey":"synthetic","webhookSecret":secret,"apiBase":"https://api-demo.airwallex.com","accountId":"account"});
    let (status,provider)=api(&app,"POST","admin/payment/providers",Some(json!({"name":"AW","provider_key":"airwallex","enabled":true,"supported_types":["airwallex"],"config":cfg})),jwt).await;
    assert_eq!(status, 201);
    let instance = &provider["data"]["id"];
    let id = uuid::Uuid::now_v7().to_string();
    let order = json!({"id":id,"user_id":owner,"status":"CANCELLED","payment_type":"airwallex","order_type":"balance","currency":"CNY","provider_key":"airwallex","provider_instance_id":instance,"wallet_only":false,"out_trade_no":"site","payment_trade_no":"intent","amount":3,"pay_amount":3,"base_points":3,"bonus_points":0,"credited_points":3,"principal_amount":3,"__archive_v1":{"provider_snapshot":{"provider_key":"airwallex","provider_instance_id":instance,"currency":"CNY","merchant_id":"account"}}});
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &order, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/payment/orders/{id}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    let stamp = format!(
        "{}.75",
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis()
    );
    let notify = async |external: &str,
                        account: &str,
                        currency: &str,
                        amount: &str,
                        valid: bool| {
        let body=json!({"name":"payment_intent.succeeded","account_id":account,"data":{"object":{"merchant_order_id":external,"id":"intent","currency":currency,"amount":amount,"status":"SUCCEEDED"}}}).to_string();
        let mut mac =
            Hmac::<sha2::Sha256>::new_from_slice(if valid { secret.as_bytes() } else { b"other" })
                .unwrap();
        mac.update(stamp.as_bytes());
        mac.update(body.as_bytes());
        let req = Request::post("/api/v1/payment/webhook/airwallex")
            .header("x-timestamp", &stamp)
            .header("x-signature", hex::encode(mac.finalize().into_bytes()))
            .body(Body::from(body))
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    };
    for (account, valid, status, credits) in [
        ("account", false, 400, 0),
        ("wrong", true, 500, 0),
        ("account", true, 200, 1),
        ("account", true, 200, 1),
    ] {
        let res = notify("site", account, "CNY", "3", valid).await;
        assert_eq!(res.status(), status);
        if status == 200 {
            assert!(to_bytes(res.into_body(), 128).await.unwrap().is_empty());
        }
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM payment_recharge_credits WHERE order_id=? AND kind='recharge'"
            )
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap(),
            credits
        );
    }
    let id=imported_cancelled_subscription(&store,&db,&owner,"airwallex",json!({"provider_key":"airwallex","provider_instance_id":instance,"merchant_id":"account","currency":"KWD"}),Some(100)).await;
    for (account, currency, amount) in [
        ("other", "KWD", "3.005"),
        ("account", "USD", "3.005"),
        ("account", "KWD", "3.011"),
    ] {
        assert_eq!(
            notify(&id, account, currency, amount, true).await.status(),
            500
        );
    }
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("admin/payment/orders/{id}"),
            None,
            jwt
        )
        .await
        .0,
        404
    );
    let (a, b) = tokio::join!(
        notify(&id, "account", "KWD", "3.005", true),
        notify(&id, "account", "KWD", "3.005", true)
    );
    assert_eq!((a.status().as_u16(), b.status().as_u16()), (200, 200));
    assert_restored_subscription(&app, &db, &id, jwt, false).await;
    let detail = api(
        &app,
        "GET",
        &format!("admin/payment/orders/{id}"),
        None,
        jwt,
    )
    .await
    .1;
    let paid = detail["data"]["auditLogs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["action"] == "ORDER_PAID")
        .unwrap();
    let amounts: Value = serde_json::from_str(paid["detail"].as_str().unwrap()).unwrap();
    assert_eq!(
        amounts["providerReportedAmount"]
            .as_number()
            .unwrap()
            .as_str(),
        "3.005"
    );
    let balance = imported_pending_recharge(
        &store,
        &db,
        &owner,
        "airwallex",
        "KWD",
        json!({"provider_instance_id":instance,"merchant_id":"account"}),
    )
    .await;
    assert_eq!(
        notify(&balance, "account", "KWD", "3.00050001", true)
            .await
            .status(),
        500
    );
    for _ in 0..2 {
        assert_eq!(
            notify(&balance, "account", "KWD", "3.0005", true)
                .await
                .status(),
            200
        );
    }
    assert_received_recharge(&app, &db, jwt, &balance, "intent", "3.0005").await;
}

#[tokio::test]
async fn airwallex_activation_requires_official_endpoint_and_masks_secrets() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            jwt
        )
        .await
        .0,
        200
    );
    let path = "admin/payment/providers";
    let key = uuid::Uuid::now_v7().to_string();
    let hook = uuid::Uuid::now_v7().to_string();
    let mut form = json!({"name":"AW","provider_key":"airwallex","enabled":true,"supported_types":["airwallex"],"limits":r#"{"airwallex":{"singleMin":6}}"#,"config":{"clientId":"client","apiKey":key,"webhookSecret":hook,"currency":" cny ","countryCode":"cn","apiBase":"https://other.example.test"}});
    assert_eq!(
        api(&app, "POST", path, Some(form.clone()), jwt).await.0,
        500
    );
    form["config"]["apiBase"] = "https://api-demo.airwallex.com/api/v1/".into();
    let (status, created) = api(&app, "POST", path, Some(form), jwt).await;
    assert_eq!(status, 201);
    let item = format!("{path}/{}", created["data"]["id"].as_str().unwrap());
    for enabled in [true, false, true] {
        let (status, updated) = api(
            &app,
            "PUT",
            &item,
            Some(json!({"enabled":enabled,"config":{"apiKey":"","webhookSecret":""}})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let (status, checkout) = api(
            &app,
            "GET",
            "payment/checkout-info",
            None,
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, if enabled { 200 } else { 404 });
        let method = &checkout["data"]["methods"]["airwallex"];
        if enabled {
            assert_eq!(method["single_min"].as_f64(), Some(6.0));
            assert_eq!(method["currency"], "CNY");
        } else {
            assert!(method.is_null());
        }
        for value in [&created, &updated, &checkout] {
            let body = value.to_string();
            assert!(!body.contains(&key) && !body.contains(&hook));
        }
    }
}

#[tokio::test]
async fn official_alipay_activation_preserves_masked_keys_and_checkout_limits() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let private = uuid::Uuid::now_v7().to_string();
    let public = uuid::Uuid::now_v7().to_string();
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_enabled":true,"payment_user_visible":true})),
            jwt
        )
        .await
        .0,
        200
    );
    let path = "admin/payment/providers";
    let mut form = json!({"name":"Official","provider_key":"alipay","enabled":true,"supported_types":["alipay"],"config":{"appId":"fixture","alipayPublicKey":public},"limits":r#"{"alipay":{"singleMin":4}}"#});
    assert_eq!(
        api(&app, "POST", path, Some(form.clone()), jwt).await.0,
        500
    );
    form["config"]["privateKey"] = json!(private);
    let (status, receipt) = api(&app, "POST", path, Some(form), jwt).await;
    assert_eq!(status, 201);
    let item = format!("{path}/{}", receipt["data"]["id"].as_str().unwrap());
    for response in [receipt, api(&app, "GET", path, None, jwt).await.1] {
        let text = response.to_string();
        assert!(!text.contains(&private) && !text.contains(&public));
    }
    for enabled in [true, false, true] {
        assert_eq!(
            api(
                &app,
                "PUT",
                &item,
                Some(json!({"enabled":enabled,"config":{"privateKey":""}})),
                jwt
            )
            .await
            .0,
            200
        );
        let (status, checkout) = api(
            &app,
            "GET",
            "payment/checkout-info",
            None,
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, if enabled { 200 } else { 404 });
        let method = &checkout["data"]["methods"]["alipay"];
        if enabled {
            assert_eq!(method["currency"], "CNY");
            assert_eq!(method["single_min"].as_f64(), Some(4.0));
        } else {
            assert!(method.is_null());
        }
    }
}

#[tokio::test]
async fn active_stripe_is_visible_until_disabled_or_deleted() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let path = "admin/payment/providers";
    let secret = uuid::Uuid::now_v7().to_string();
    let mut form = json!({"provider_key":"stripe","name":"Card","enabled":true,
        "supported_types":["card","link"],"limits":r#"{"stripe":{"singleMin":2}}"#,
        "config":{"currency":" usd ","publishableKey":"pk_test_first"}});
    assert_eq!(
        api(&app, "POST", path, Some(form.clone()), jwt).await.0,
        500
    );
    form["config"]["secretKey"] = json!(secret);
    let (status, receipt) = api(&app, "POST", path, Some(form), jwt).await;
    assert_eq!(status, 201);
    assert!(!receipt.to_string().contains(&secret));
    let item = format!("{path}/{}", receipt["data"]["id"].as_str().unwrap());
    let (s, list) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(s, 200);
    assert_eq!(list["data"][0]["enabled"], true);
    assert!(!list.to_string().contains(&secret));
    let (s, err) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"config":{"currency":"US1"}})),
        jwt,
    )
    .await;
    assert_eq!(s, 500);
    assert!(!err.to_string().contains(&secret));
    for enabled in [true, false, true] {
        assert_eq!(
            api(&app, "PUT", &item, Some(json!({"enabled":enabled})), jwt)
                .await
                .0,
            200
        );
        let (s, view) = api(&app, "GET", "payment/checkout-info", None, jwt).await;
        assert_eq!(s, 200);
        assert!(!view.to_string().contains(&secret));
        assert_eq!(
            view["data"]["stripe_publishable_key"],
            if enabled { "pk_test_first" } else { "" }
        );
        if enabled {
            assert_eq!(view["data"]["methods"]["stripe"]["currency"], "USD");
            assert_eq!(
                view["data"]["methods"]["stripe"]["single_min"].as_f64(),
                Some(2.0)
            );
        } else {
            assert!(view["data"]["methods"].get("stripe").is_none());
        }
    }
    assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    let (s, view) = api(&app, "GET", "payment/checkout-info", None, jwt).await;
    assert_eq!(s, 200);
    assert!(view["data"]["methods"].get("stripe").is_none());
    assert_eq!(view["data"]["stripe_publishable_key"], "");
}

#[tokio::test]
async fn disabled_provider_creation_preserves_config_without_returning_credentials() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let secret = uuid::Uuid::now_v7().to_string();
    let form = json!({"provider_key":"stripe","name":"Card","config":{"SecretKey":secret,"currency":"CNY"},
        "supported_types":["card","link"],"refund_enabled":true,"allow_user_refund":true});
    let path = "admin/payment/providers";
    let (status, receipt) = api(&app, "POST", path, Some(form), jwt).await;
    assert_eq!(status, 201);
    assert!(!receipt.to_string().contains(&secret));
    let (s, r) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(s, 200);
    let row = &r["data"][0];
    assert_eq!(row["id"], receipt["data"]["id"]);
    assert_eq!(row["config"], json!({"currency":"CNY"}));
    assert_eq!(row["enabled"], false);
    assert_eq!(row["supported_types"], json!(["card", "link"]));
    let (_, eligible) = api(
        &app,
        "GET",
        "payment/orders/refund-eligible-providers",
        None,
        jwt,
    )
    .await;
    assert_eq!(
        eligible["data"]["provider_instance_ids"],
        json!([row["id"]])
    );
    let envelope: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM managed_payment_providers")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(
        !envelope
            .windows(secret.len())
            .any(|w| w == secret.as_bytes())
    );
    let item = format!("{path}/{}", row["id"].as_str().unwrap());
    let (status,edited)=api(&app,"PUT",&item,Some(json!({"name":"Renamed","config":{"SecretKey":"","currency":"USD"},"refund_enabled":false})),jwt).await;
    assert_eq!(status, 200);
    assert!(!edited.to_string().contains(&secret));
    assert_eq!(edited["data"]["created_at"], receipt["data"]["created_at"]);
    let (_, refreshed) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(refreshed["data"][0]["config"], json!({"currency":"USD"}));
    assert_eq!(refreshed["data"][0]["allow_user_refund"], false);
    let (status, removed) = api(&app, "DELETE", &item, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(removed["data"], json!({"message":"deleted"}));
    assert_eq!(api(&app, "GET", path, None, jwt).await.1["data"], json!([]));
    assert_eq!(
        api(
            &app,
            "GET",
            "payment/orders/refund-eligible-providers",
            None,
            jwt
        )
        .await
        .1["data"]["provider_instance_ids"],
        json!([])
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn imported_stripe_credentials_are_restored_under_the_original_id() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let jwt = admin["access_token"].as_str();
    sqlx::raw_sql(
        r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'fixture',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'fixture',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'fixture',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'fixture',0,0,0,0);
        INSERT INTO legacy_payment_config VALUES(1,'fixture','{}','pk_test_original',1,0);"#,
    )
    .execute(&db)
    .await
    .unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let original = json!({"id":id,"provider_key":"stripe","name":"Original","enabled":true,
        "supported_types":["card"],"sort_order":3,"config":{"currency":"USD","publishableKey":"pk_test_original"},
        "refund_enabled":true,"allow_user_refund":true,"limits":"","payment_mode":""});
    let mut tx = db.begin().await.unwrap();
    store
        .install_masked_provider_directory(&mut tx, "fixture", std::slice::from_ref(&original))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let list = "admin/payment/providers";
    let item = format!("{list}/{id}");
    let secret = uuid::Uuid::now_v7().to_string();
    let patch = json!({"config":{"secretKey":secret}});
    assert_eq!(
        api(
            &app,
            "PUT",
            &item,
            Some(patch.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            &item,
            Some(json!({"config":{"secretKey":" "}})),
            jwt
        )
        .await
        .0,
        503
    );
    let invalid = json!({"config":{"secretKey":secret,"currency":"bad1"}});
    assert_eq!(api(&app, "PUT", &item, Some(invalid), jwt).await.0, 500);
    assert_eq!(
        api(&app, "GET", list, None, jwt).await.1["data"],
        json!([original])
    );
    let order = uuid::Uuid::now_v7().to_string();
    let pending = json!({"id":order,"user_id":owner,"provider_instance_id":id,"status":"PENDING","order_type":"balance","payment_type":"stripe"});
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &pending, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, conflict) = api(&app, "PUT", &item, Some(patch.clone()), jwt).await;
    assert_eq!(status, 409);
    assert_eq!(conflict["metadata"], json!({"count":"1"}));
    let writes: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM managed_payment_providers)+(SELECT count(*) FROM removed_payment_providers)").fetch_one(&db).await.unwrap();
    assert_eq!(writes, 0);
    sqlx::query("DELETE FROM payment_history_records WHERE id=?")
        .bind(order)
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        let (status, saved) = api(&app, "PUT", &item, Some(patch.clone()), jwt).await;
        assert_eq!(status, 200);
        assert_eq!(saved["data"]["id"], id);
        assert!(!saved.to_string().contains(&secret));
        assert_eq!(
            api(&app, "GET", list, None, jwt).await.1["data"],
            json!([original])
        );
    }
    let channels: i64 =
        sqlx::query_scalar("SELECT count(*) FROM active_payment_channels WHERE id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(channels, 1);
    assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    assert_eq!(api(&app, "GET", list, None, jwt).await.1["data"], json!([]));
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn provider_deletion_protects_pending_orders_and_keeps_completed_history() {
    let admin_id = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids(&admin_id, &owner).await;
    let admin = login(&app, &admin_id).await;
    let jwt = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let path = "admin/payment/providers";
    let (_, r) = api(
        &app,
        "POST",
        path,
        Some(json!({"provider_key":"stripe","name":"Test"})),
        jwt,
    )
    .await;
    let id = r["data"]["id"].as_str().unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    let mut complete = String::new();
    for status in ["PENDING", "PAID", "RECHARGING", "COMPLETED"] {
        let order = uuid::Uuid::now_v7().to_string();
        let doc = json!({"id":order,"user_id":owner,"provider_instance_id":id,"status":status,"order_type":"balance","payment_type":"stripe"});
        store
            .import_payment_history_record(&mut tx, "order", &doc, 1, None)
            .await
            .unwrap();
        if status == "COMPLETED" {
            complete = order;
        }
    }
    tx.commit().await.unwrap();
    let item = format!("{path}/{id}");
    let (status, r) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"config":{"currency":"USD"}})),
        jwt,
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(r["metadata"], json!({"count":"3"}));
    let (status, _) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"name":"Renamed","sort_order":4})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let (s, r) = api(&app, "DELETE", &item, None, jwt).await;
    assert_eq!(s, 409);
    assert_eq!(r["reason"], "PENDING_ORDERS");
    assert!(
        r["message"]
            .as_str()
            .unwrap()
            .contains("3 in-progress orders")
    );
    sqlx::query(
        "DELETE FROM payment_history_records WHERE status IN ('PENDING','PAID','RECHARGING')",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    let (s, r) = api(
        &app,
        "GET",
        &format!("admin/payment/orders/{complete}"),
        None,
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(r["data"]["order"]["provider_instance_id"], id);
}

#[tokio::test]
async fn provider_directory_requires_admin_and_complete_source() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let path = "admin/payment/providers";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let (s, r) = api(&app, "GET", path, None, admin["access_token"].as_str()).await;
    assert_eq!(s, 200);
    assert_eq!(r["data"], json!([]));
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, admin["access_token"].as_str())
            .await
            .0,
        503
    );
}

#[tokio::test]
async fn recharge_orders_resolve_stripe_aliases_and_reject_unusable_currencies() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids("a", &owner).await;
    let member = login(&app, &owner).await;
    let jwt = member["access_token"].as_str();
    sqlx::raw_sql(
        r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'src',0,0,0,0);
        INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
        INSERT INTO legacy_payment_config VALUES(1,'src','{"payment_enabled":"true"}','',0,1);
        INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);
        INSERT INTO checkout_channel_snapshot VALUES(1,'src','[]','','');"#,
    )
    .execute(&db)
    .await
    .unwrap();
    let channel = |c| json!({"provider":"stripe","types":["card","link"],"currency":c,"names":{},"limits":{}});
    // Keep checkout open with a distinct CNY method so that failures exercise
    // Stripe-specific validation, including the missing and mixed currency cases.
    let alternate = json!({"provider":"airwallex","types":["airwallex"],"currency":"CNY","names":{},"limits":{}});
    for (channels, method, status, reason, metadata) in [
        (
            json!([alternate]),
            " card ",
            503,
            "PAYMENT_GATEWAY_ERROR",
            json!({"payment_type":"stripe"}),
        ),
        (
            json!([alternate, channel("USD")]),
            "link",
            400,
            "UNSUPPORTED_RECHARGE_CURRENCY",
            json!({"currency":"USD"}),
        ),
        (
            json!([alternate, channel("USD"), channel("CNY")]),
            "stripe",
            503,
            "PAYMENT_METHOD_CURRENCY_CONFLICT",
            json!({"payment_type":"stripe"}),
        ),
    ] {
        sqlx::query("UPDATE checkout_channel_snapshot SET channels=?")
            .bind(channels.to_string())
            .execute(&db)
            .await
            .unwrap();
        let (s, r) = api(
            &app,
            "POST",
            "payment/orders",
            Some(json!({"amount":5,"payment_type":method})),
            jwt,
        )
        .await;
        assert_eq!((s, r["reason"].as_str()), (status, Some(reason)));
        assert_eq!(r["metadata"], metadata);
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM current_payment_orders")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    let instance = uuid::Uuid::now_v7().to_string();
    let unknown = json!([{"provider":"obsolete","types":["custom"],"currency":"CNY","names":{},"limits":{},
        "instance":{"id":instance,"sort_order":0,"payment_mode":"redirect"}}]);
    sqlx::query("UPDATE checkout_channel_snapshot SET channels=?")
        .bind(unknown.to_string())
        .execute(&db)
        .await
        .unwrap();
    let (s, r) = api(
        &app,
        "POST",
        "payment/orders",
        Some(json!({"principal_amount":5,"payment_type":"custom"})),
        jwt,
    )
    .await;
    assert_eq!(s, 503);
    assert_eq!(r["reason"], "PAYMENT_PROVIDER_MISCONFIGURED");
    assert_eq!(
        r["metadata"],
        json!({"provider":"obsolete","instance_id":instance})
    );
    let (s, orders) = api(&app, "GET", "payment/orders/my?status=FAILED", None, jwt).await;
    assert_eq!(s, 200);
    assert_eq!(orders["data"]["total"], 1);
    let failed = &orders["data"]["items"][0];
    assert_eq!(failed["provider_instance_id"], instance);
    assert_eq!(failed["status"], "FAILED");
    assert_eq!(failed["principal_amount"], 5);
    assert_eq!(failed["pay_amount"], 5);
    assert_eq!(failed["credited_points"], 5);
    assert!(failed.get("paid_at").is_none());
    assert!(failed.get("provider_key").is_none());
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn migrated_recharges_limit_pending_count_and_paid_principal_by_owner() {
    let owner = uuid::Uuid::now_v7().to_string();
    let other = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids(&other, &owner).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let member = login(&app, &owner).await;
    let jwt = member["access_token"].as_str();
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'source',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'source',7,0,0,0);
        INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
        INSERT INTO legacy_payment_config VALUES(1,'source','{"payment_enabled":"true","MAX_PENDING_ORDERS":"1","DAILY_RECHARGE_LIMIT":"1.30"}','',0,1);
        INSERT INTO checkout_channel_snapshot VALUES(1,'source','[{"instance":{"id":"00000000-0000-4000-8000-000000000001","sort_order":0,"payment_mode":""},"provider":"alipay","types":["alipay"],"currency":"CNY","names":{},"limits":{}}]','','');
        INSERT INTO legacy_payment_access_policy VALUES(1,'source',0);"#).execute(&db).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let pending = uuid::Uuid::now_v7().to_string();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let today = now.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
    let yesterday = today - chrono::Duration::microseconds(1);
    for (user, kind, status, paid_at, principal) in [
        (&owner, "balance", "PENDING", None, 1),
        (&owner, "subscription", "PENDING", None, 100),
        (&other, "balance", "PENDING", None, 100),
        (&owner, "subscription", "COMPLETED", Some(today), 100),
        (&other, "balance", "COMPLETED", Some(today), 100),
        (&owner, "balance", "COMPLETED", Some(yesterday), 100),
    ] {
        let id = if user == &owner && kind == "balance" && status == "PENDING" {
            pending.clone()
        } else {
            uuid::Uuid::now_v7().to_string()
        };
        let doc = json!({"id":id,"user_id":user,"order_type":kind,"status":status,"paid_at":paid_at,"principal_amount":principal});
        store
            .import_payment_history_record(&mut tx, "order", &doc, 0, None)
            .await
            .unwrap();
    }
    let refunded = json!({"id":uuid::Uuid::now_v7().to_string(),"user_id":owner,"order_type":"balance",
        "status":"REFUNDED","paid_at":today,"principal_amount":0.10,"pay_amount":0.11,"amount":50});
    store
        .import_payment_history_record(&mut tx, "order", &refunded, 0, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let submit = |amount| {
        api(
            &app,
            "POST",
            "payment/orders",
            Some(json!({"principal_amount":amount,"payment_type":"alipay"})),
            jwt,
        )
    };
    let (s, r) = submit(1.21).await;
    assert_eq!(s, 429);
    assert_eq!(r["reason"], "TOO_MANY_PENDING");
    assert_eq!(r["metadata"], json!({"max":"1"}));
    sqlx::query("INSERT INTO legacy_order_inventory(id,inventory_status) VALUES(?,'NONE')")
        .bind(&pending)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO order_cancellations(id,order_id,source_id,actor_id,actor_kind,created_us,created_at) VALUES('c',?,'source',?,'user',1,'1970-01-01T00:00:00Z')")
        .bind(pending).bind(&owner).execute(&db).await.unwrap();
    for indexed in [true, false] {
        if !indexed {
            sqlx::query("UPDATE payment_report_dates SET ready=0,paid_us=NULL WHERE order_id=?")
                .bind(refunded["id"].as_str().unwrap())
                .execute(&db)
                .await
                .unwrap();
        }
        let (s, r) = submit(1.21).await;
        assert_eq!(s, 429);
        assert_eq!(r["reason"], "DAILY_LIMIT_EXCEEDED");
        assert_eq!(r["metadata"], json!({"remaining":"1.20"}));
    }
    let (s, r) = submit(1.20).await;
    // At the exact limit this request reaches the external payment stage.
    assert_eq!(
        (s, r["reason"].as_str()),
        (503, Some("PAYMENT_ORDER_CREATION_UNAVAILABLE"))
    );
}

#[tokio::test]
async fn wallet_purchase_commits_receipt_and_entitlement_together() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let jwt = member["access_token"].as_str();
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'source',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_stock_manifest VALUES(1,'source',0,0,0,0,0);
        INSERT INTO legacy_pending_manifest VALUES(1,'source',0,0,0,0,0);
        INSERT INTO legacy_reset_card_manifest VALUES(1,'source',0,0,0,0,0,0);
        INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
        INSERT INTO legacy_payment_config VALUES(1,'source','{"payment_enabled":"true"}','',0,1);
        INSERT INTO legacy_payment_access_policy VALUES(1,'source',0);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('g','Plan group','openai','subscription');
        INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us) VALUES('p','g','Plan','1.25',1,0,0);
        UPDATE wallet_balances SET recharge_balance='5.00000000';
        CREATE TRIGGER fail_settlement BEFORE INSERT ON subscription_hold_settlements BEGIN SELECT RAISE(ABORT,'fixture'); END;"#).execute(&db).await.unwrap();
    use sha2::{Digest, Sha256};
    let user_locale = format!("notification_email_locale:user:{owner}");
    let email_locale = format!(
        "notification_email_locale:email:{}",
        hex::encode(Sha256::digest(format!("{owner}@example.test")))
    );
    sqlx::query("INSERT INTO notification_email_locales VALUES(?,'en'),(?,'en')")
        .bind(&user_locale)
        .bind(&email_locale)
        .execute(&db)
        .await
        .unwrap();
    let body = json!({"order_type":"subscription","plan_id":"p","use_balance":true});
    let buy = |language: &'static str| {
        let router = app.clone();
        let request = Request::post("/api/v1/payment/orders")
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("content-type", "application/json")
            .header("accept-language", language)
            .header("host", "panel.example.test:8443")
            .header("referer", "https://panel.example.test:8443/payment")
            .header("x-forwarded-for", "203.0.113.10")
            .extension(axum::extract::ConnectInfo(
                "192.0.2.20:10000".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::from(body.to_string()))
            .unwrap();
        async move {
            let response = router.oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let data: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 262144).await.unwrap())
                    .unwrap();
            (status, data)
        }
    };
    assert!(buy("fr,zh-Hant;q=0.4,en;q=0.9").await.0 >= 500);
    let locales: Vec<String> =
        sqlx::query_scalar("SELECT value FROM notification_email_locales WHERE name IN (?,?)")
            .bind(&user_locale)
            .bind(&email_locale)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(locales, ["zh", "zh"]);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM payment_history_records")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sqlx::query("DROP TRIGGER fail_settlement")
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER fail_locale BEFORE UPDATE ON notification_email_locales
        BEGIN SELECT RAISE(ABORT,'fixture'); END;",
    )
    .execute(&db)
    .await
    .unwrap();
    let (first, other) = tokio::join!(buy("en-US"), buy("en-US"));
    sqlx::query("DROP TRIGGER fail_locale")
        .execute(&db)
        .await
        .unwrap();
    let (sale, sold_out) = if first.0 == 200 {
        (first, other)
    } else {
        (other, first)
    };
    assert_eq!(sold_out.0, 409);
    assert_eq!(sold_out.1["reason"], "PLAN_SOLD_OUT");
    sqlx::query("UPDATE managed_payment_plans SET stock_quantity=2 WHERE id='p'")
        .execute(&db)
        .await
        .unwrap();
    for (state, (status, r)) in [("active", sale), ("pending", buy(" ").await)] {
        assert_eq!(status, 200, "{r}");
        let receipt = &r["data"];
        assert_eq!(receipt["activation_status"], state);
        assert_eq!(receipt["status"], "COMPLETED");
        assert_eq!(receipt["wallet_recharge_amount"].as_f64(), Some(1.25));
        assert_eq!(receipt["currency"], "");
        let id = receipt["order_id"].as_str().unwrap();
        let (status, r) = api(&app, "GET", &format!("payment/orders/{id}"), None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(r["data"]["status"], "COMPLETED");
        for key in ["client_ip", "src_host", "src_url"] {
            assert!(receipt.get(key).is_none());
            assert!(r["data"].get(key).is_none());
        }
        let (status, detail) = api(
            &app,
            "GET",
            &format!("admin/payment/orders/{id}"),
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(detail["data"]["order"]["status"], "COMPLETED");
        assert_eq!(detail["data"]["order"]["client_ip"], "192.0.2.20");
        assert_eq!(
            detail["data"]["order"]["src_host"],
            "panel.example.test:8443"
        );
        assert_eq!(
            detail["data"]["order"]["src_url"],
            "https://panel.example.test:8443/payment"
        );
        assert_eq!(
            detail["data"]["auditLogs"][0]["action"],
            "SUBSCRIPTION_ASSIGNED"
        );
        assert_eq!(
            detail["data"]["auditLogs"][1]["action"],
            "SUBSCRIPTION_SUCCESS"
        );
    }
    let (s, r) = buy(" ").await;
    assert_eq!(s, 409);
    assert_eq!(r["reason"], "SUBSCRIPTION_PLATFORM_PENDING_EXISTS");
    let balance: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id=?")
            .bind(owner)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(balance, "2.50000000");
}

#[tokio::test]
async fn order_submission_validates_recharge_and_wallet_only_subscription_input() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let jwt = member["access_token"].as_str();
    let path = "payment/orders";
    assert_eq!(api(&app, "POST", path, Some(json!({})), None).await.0, 401);
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'source',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_stock_manifest VALUES(1,'source',0,0,0,0,0);
        INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
        INSERT INTO legacy_payment_config VALUES(1,'source','{"payment_enabled":"true","MAX_RECHARGE_AMOUNT":"10"}','',0,1);
        INSERT INTO legacy_payment_access_policy VALUES(1,'source',0);"#).execute(&db).await.unwrap();
    for (body, status, reason) in [
        (
            json!({"amount":1,"principal_amount":1}),
            400,
            "CONFLICTING_AMOUNT_FIELDS",
        ),
        (json!({"order_type":"unknown"}), 400, "INVALID_ORDER_TYPE"),
        (json!({"principal_amount":1.001}), 400, "INVALID_AMOUNT"),
        (
            json!({"amount":0,"principal_amount":5}),
            400,
            "PAYMENT_METHOD_REQUIRED",
        ),
        (
            json!({"order_type":"subscription"}),
            400,
            "SUBSCRIPTION_POINTS_PAYMENT_REQUIRED",
        ),
        (
            json!({"order_type":"subscription","use_balance":true,"payment_type":"stripe"}),
            400,
            "SUBSCRIPTION_EXTERNAL_PAYMENT_DISABLED",
        ),
        (
            json!({"order_type":"subscription","use_balance":true}),
            400,
            "INVALID_INPUT",
        ),
        (
            json!({"order_type":"subscription","use_balance":true,"plan_id":"missing"}),
            404,
            "PLAN_NOT_AVAILABLE",
        ),
    ] {
        let (s, r) = api(&app, "POST", path, Some(body), jwt).await;
        assert_eq!((s, r["reason"].as_str()), (status, Some(reason)));
    }
    let (s, r) = api(
        &app,
        "POST",
        path,
        Some(json!({"principal_amount":10.01})),
        jwt,
    )
    .await;
    assert_eq!(s, 400);
    assert_eq!(r["metadata"], json!({"min":"1.00","max":"10.00"}));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM current_payment_orders")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn member_catalog_filters_sale_and_localizes_group_while_respecting_both_switches() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let jwt = member["access_token"].as_str().unwrap();
    let plans = "payment/plans";
    assert_eq!(api(&app, "GET", plans, None, None).await.0, 401);
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'source',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
        INSERT INTO legacy_payment_config VALUES(1,'source','{"payment_enabled":"true","subscription_enabled":"off"}','',0,1);
        INSERT INTO legacy_payment_access_policy VALUES(1,'source',0);"#).execute(&db).await.unwrap();
    let (s, cfg) = api(&app, "GET", "payment/config", None, Some(jwt)).await;
    assert_eq!(s, 200);
    assert_eq!(cfg["data"]["subscription_enabled"], false);
    let (s, off) = api(&app, "GET", plans, None, Some(jwt)).await;
    assert_eq!(s, 200);
    assert_eq!(off["data"], json!([]));
    sqlx::raw_sql(r#"UPDATE legacy_payment_config SET settings='{"payment_enabled":"true"}';
        INSERT INTO legacy_stock_manifest VALUES(1,'source',0,0,0,0,0);
        INSERT INTO groups(id,name,platform,i18n,config) VALUES('g','base','openai','{"en":{"name":"English"}}','{"peak_rate_enabled":true,"peak_rate_multiplier":1.75,"peak_start":"11:00","daily_limit_usd":20}');
        INSERT INTO managed_payment_plans(id,group_id,name,price,for_sale,stock_quantity,features,created_us,updated_us) VALUES
        ('a','g','Sold out','12.50',1,0,'one'||char(10)||'two',1,2),
        ('b','g','Open','3.00',1,NULL,'',1,2),
        ('d','missing','Orphan','3.00',1,NULL,'',1,2),
        ('c','g','Off sale','5.00',0,1,'',1,2);"#).execute(&db).await.unwrap();
    let req = Request::get("/api/v1/payment/plans")
        .header("authorization", format!("Bearer {jwt}"))
        .header("accept-language", "en-US")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    let data: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 32768).await.unwrap()).unwrap();
    let rows = data["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["group_name"], "English");
    assert_eq!(rows[0]["peak_rate_multiplier"], 1.75);
    assert_eq!(rows[0]["daily_limit_points"], 20);
    assert_eq!(rows[0]["stock_available"], 0);
    assert_eq!(rows[0]["features"], "one\ntwo");
    for key in ["stock_frozen", "stock_quantity", "created_at", "updated_at"] {
        assert!(rows[0].get(key).is_none());
    }
    assert_eq!(rows[1]["group_name"], "English");
    assert_eq!(rows[1].get("weekly_limit_points"), Some(&Value::Null));
    assert_eq!(rows[1].get("stock_available"), Some(&Value::Null));
    assert_eq!(rows[1]["peak_rate_multiplier"], 1.75);
    let checkout = "payment/checkout-info";
    assert_eq!(api(&app, "GET", checkout, None, None).await.0, 401);
    assert_eq!(api(&app, "GET", checkout, None, Some(jwt)).await.0, 503);
    sqlx::raw_sql(r#"INSERT INTO checkout_channel_snapshot VALUES(1,'source','[{"provider":"alipay","types":["alipay"],"currency":"CNY","names":{},"limits":{}}]','','');
        UPDATE wallet_balances SET recharge_balance='3.12345678',bonus_balance='2.00000000',frozen_recharge_balance='0.50000000' WHERE user_id='b';"#).execute(&db).await.unwrap();
    let (s, data) = api(
        &app,
        "GET",
        "payment/checkout-info?user_id=a",
        None,
        Some(jwt),
    )
    .await;
    assert_eq!(s, 200);
    let checkout_data = &data["data"];
    assert_eq!(checkout_data["methods"]["alipay"]["currency"], "CNY");
    assert_eq!(
        checkout_data["wallet"]["available_balance"].to_string(),
        "5.12345678"
    );
    assert_eq!(
        checkout_data["wallet"]["total_balance"].to_string(),
        "5.62345678"
    );
    assert!(checkout_data["wallet"].get("total_recharged").is_none());
    assert_eq!(checkout_data["plans"][0]["features"], json!(["one", "two"]));
    assert!(checkout_data["plans"][0].get("sort_order").is_none());
    assert!(checkout_data["plans"][0].get("for_sale").is_none());
    assert_eq!(checkout_data["stripe_publishable_key"], "");
    sqlx::query("UPDATE legacy_payment_config SET public_enabled=0,settings='{}'")
        .execute(&db)
        .await
        .unwrap();
    for path in [plans, "payment/config", checkout] {
        assert_eq!(api(&app, "GET", path, None, Some(jwt)).await.0, 404);
    }
}

#[tokio::test]
async fn native_public_payment_disabled_and_unproven_legacy_not_certified() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let normal = login(&app, "b").await;
    let path = "admin/payment/config";
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", path, None, normal["access_token"].as_str())
            .await
            .0,
        403
    );
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["payment_enabled"],
        false
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, admin["access_token"].as_str())
            .await
            .0,
        503
    );
}

#[tokio::test]
async fn certified_import_preserves_null_tiers_and_requires_usable_payment_methods() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let bearer = admin["access_token"].as_str();
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'source',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'source',0,0,0,0);
        INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
        INSERT INTO legacy_payment_config VALUES(1,'source','{"payment_enabled":"true","recharge_bonus_percent_tiers":"null"}','',0,1);"#).execute(&db).await.unwrap();
    let path = "admin/payment/config";
    let (status, body) = api(&app, "GET", path, None, bearer).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"].get("recharge_bonus_tiers"), Some(&Value::Null));
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["payment_enabled"],
        false
    );
    let (s, _) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"payment_user_visible":true})),
        bearer,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["payment_enabled"],
        false
    );
    let patch = json!({"recharge_bonus_tiers":[{"api_unused":true,"min_amount":5,"bonus_percent":1.25}],
        "cancel_rate_limit_window_mode":"fixed","payment_visible_method_wxpay_enabled":true});
    assert_eq!(
        api(&app, "PUT", path, Some(patch.clone()), bearer).await.0,
        200
    );
    assert_eq!(api(&app, "PUT", path, Some(patch), bearer).await.0, 200);
    let copied = api(&app, "GET", path, None, bearer).await.1;
    assert_eq!(
        copied["data"]["recharge_bonus_tiers"],
        json!([{"threshold_cny":5,"bonus_percent":1.25}])
    );
    assert_eq!(copied["data"]["cancel_rate_limit_window_mode"], "fixed");
    let unchanged: String = sqlx::query_scalar(
        "SELECT settings->>'recharge_bonus_percent_tiers' FROM legacy_payment_config",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(unchanged, "null");
    let (recorded, fixed): (i64,i64)=sqlx::query_as("SELECT count(*),count(CASE WHEN name='CANCEL_RATE_LIMIT_WINDOW_MODE' THEN 1 END) FROM current_payment_overrides").fetch_one(&db).await.unwrap();
    assert_eq!((recorded, fixed), (3, 1));
    let original: bool = sqlx::query_scalar("SELECT public_enabled FROM legacy_payment_config")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(original);
    for change in [
        "UPDATE legacy_payment_config SET public_enabled=0",
        "UPDATE legacy_payment_config SET public_enabled=1; UPDATE legacy_payment_order_manifest SET source_id='other'",
    ] {
        sqlx::raw_sql(change).execute(&db).await.unwrap();
        assert_eq!(api(&app, "GET", path, None, bearer).await.0, 503);
        let (_, public) = api(&app, "GET", "settings/public", None, None).await;
        assert_eq!(public["data"]["payment_enabled"], false);
    }
}
#[tokio::test]
async fn wechat_payment_callback_rejects_missing_browser_state() {
    let (_dir, app, _) = fixture().await;
    let req =
        Request::get("/api/v1/auth/oauth/wechat/payment/callback?state=unexpected&code=synthetic")
            .body(Body::empty())
            .unwrap();
    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), 302);
    assert!(
        response.headers()["location"]
            .to_str()
            .unwrap()
            .starts_with("/auth/wechat/payment/callback#error=invalid_state")
    );
    assert_eq!(response.headers().get_all("set-cookie").iter().count(), 4);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn wechat_checkout_requests_authorization_before_enforcing_recharge_limits() {
    use base64::{
        Engine,
        engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    };
    use hmac::{Hmac, Mac};
    use rsa::{
        RsaPrivateKey,
        pkcs8::{EncodePrivateKey, EncodePublicKey},
    };
    use sha2::Sha256;

    const SIGNER: &str = "synthetic-checkout-test-signer";
    if std::env::var("PAYMENT_RESUME_SIGNING_KEY").as_deref() != Ok(SIGNER) {
        let test = std::thread::current();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.name().unwrap()])
            .env("PAYMENT_RESUME_SIGNING_KEY", SIGNER)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let config = json!({"appId":"base","mpAppId":"checkout","mchId":"merchant","certSerial":"serial",
        "publicKeyId":"platform","apiV3Key":uuid::Uuid::now_v7().simple().to_string(),
        "privateKey":STANDARD.encode(key.to_pkcs8_der().unwrap().as_bytes()),
        "publicKey":STANDARD.encode(key.to_public_key().to_public_key_der().unwrap().as_bytes())});
    for (method, path, input, expected) in [
        (
            "PUT",
            "admin/settings",
            json!({"wechat_connect_mp_enabled":true,"wechat_connect_mp_app_id":"checkout","wechat_connect_mp_app_secret":"synthetic"}),
            200,
        ),
        (
            "PUT",
            "admin/payment/config",
            json!({"enabled":true,"min_amount":1,"max_pending_orders":1,"daily_limit":5}),
            200,
        ),
        (
            "POST",
            "admin/payment/providers",
            json!({"provider_key":"wxpay","name":"WeChat","enabled":true,
            "supported_types":["wxpay"],"config":config}),
            201,
        ),
    ] {
        assert_eq!(
            api(
                &app,
                method,
                path,
                Some(input),
                admin["access_token"].as_str()
            )
            .await
            .0,
            expected
        );
    }
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let id = uuid::Uuid::now_v7().to_string();
    let pending = json!({"id":id,"user_id":owner,"order_type":"balance","payment_type":"wxpay",
        "status":"PENDING","created_at":now,"principal_amount":3,"pay_amount":3});
    store
        .import_payment_history_record(
            &mut *db.acquire().await.unwrap(),
            "order",
            &pending,
            now.timestamp_micros(),
            None,
        )
        .await
        .unwrap();
    let claims = json!({"tk":"wechat_payment_resume","openid":"synthetic-openid","pt":"wxpay",
        "amt":"6","ot":"balance","iat":now.timestamp(),"exp":now.timestamp()+600});
    let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap());
    let mut signer = Hmac::<Sha256>::new_from_slice(SIGNER.as_bytes()).unwrap();
    signer.update(encoded.as_bytes());
    let token = format!(
        "{encoded}.{}",
        URL_SAFE_NO_PAD.encode(signer.finalize().into_bytes())
    );
    for (max_pending, reason) in [(1, "TOO_MANY_PENDING"), (2, "DAILY_LIMIT_EXCEEDED")] {
        assert_eq!(
            api(
                &app,
                "PUT",
                "admin/payment/config",
                Some(json!({"max_pending_orders":max_pending})),
                admin["access_token"].as_str()
            )
            .await
            .0,
            200
        );
        let request = Request::post("/api/v1/payment/orders")
            .header(
                "authorization",
                format!("Bearer {}", member["access_token"].as_str().unwrap()),
            )
            .header("user-agent", "MicroMessenger")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"principal_amount":6,"payment_type":"wxpay"}).to_string(),
            ))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 200);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(body["data"]["result_type"], "oauth_required");
        assert_eq!(body["data"]["oauth"]["appid"], "checkout");
        let url = body["data"]["oauth"]["authorize_url"].as_str().unwrap();
        assert!(url.starts_with("/api/v1/auth/oauth/wechat/payment/start?"));
        let (status, body) = api(
            &app,
            "POST",
            "payment/orders",
            Some(json!({"wechat_resume_token":token})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 429);
        assert_eq!(body["reason"], reason);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM current_payment_orders WHERE parent=?"
            )
            .bind(&owner)
            .fetch_one(&db)
            .await
            .unwrap(),
            1
        );
    }
}

#[tokio::test]
async fn panel_and_payment_editor_share_settings_and_reject_partial_writes() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let token = member["access_token"].as_str();
    let path = "admin/payment/config";
    assert_eq!(
        api(&app, "PUT", path, Some(json!({"enabled":true})), token)
            .await
            .0,
        403
    );
    for (value, expected) in [
        (
            json!({"recharge_bonus_tiers":[{"threshold_cny":1,"bonus_percent":1},{"min_amount":1,"bonus_percent":3}]}),
            "INVALID_RECHARGE_BONUS_TIERS",
        ),
        (
            json!({"api_unused":1,"refund_fee_rate":-0.1}),
            "INVALID_REFUND_FEE_RATE",
        ),
        (
            json!({"balance_recharge_multiplier":0}),
            "INVALID_BALANCE_RECHARGE_MULTIPLIER",
        ),
    ] {
        let (status, body) = api(&app, "PUT", path, Some(value), jwt).await;
        assert_eq!(status, 400);
        assert_eq!(body["reason"], expected);
    }
    let patch = json!({"enabled":true,"refund_fee_rate":0,"help_text":"fixture","subscription_usd_to_cny_rate":7.12345,
        "recharge_bonus_tiers":[{"min_amount":"9.20","bonus_percent":2}]});
    assert_eq!(api(&app, "PUT", path, Some(patch), jwt).await.0, 200);
    let panel = api(&app, "GET", "admin/settings", None, jwt).await.1;
    assert_eq!(panel["data"]["payment_help_text"], "fixture");
    assert_eq!(
        panel["data"]["payment_subscription_usd_to_cny_rate"],
        json!(7.12345)
    );
    assert_eq!(
        panel["data"]["payment_recharge_bonus_tiers"],
        json!([{"threshold_cny":9.2,"bonus_percent":2}])
    );
    let invalid = json!({"payment_help_text":"invalid write","payment_recharge_fee_rate":2.345});
    assert_eq!(
        api(&app, "PUT", "admin/settings", Some(invalid), jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"]["help_text"],
        "fixture"
    );
    let clear = json!({"payment_recharge_bonus_tiers":[],"payment_help_text":"","payment_recharge_fee_rate":1.25,
        "payment_enabled_types":["card","link"],"payment_visible_method_alipay_source":"official"});
    let (status, panel) = api(&app, "PUT", "admin/settings", Some(clear), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        panel["data"]["payment_visible_method_alipay_source"],
        "official_alipay"
    );
    let (status, cfg) = api(&app, "GET", "payment/config", None, token).await;
    assert_eq!(status, 200);
    assert_eq!(cfg["data"]["recharge_bonus_tiers"], json!([]));
    assert_eq!(cfg["data"]["enabled_payment_types"], json!(["stripe"]));
    assert_eq!(cfg["data"]["refund_fee_rate"], 0);
    assert_eq!(cfg["data"]["recharge_fee_rate"], json!(1.25));
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"payment_user_visible":false})),
            jwt
        )
        .await
        .0,
        200
    );
    for enabled in [false, true] {
        assert_eq!(
            api(
                &app,
                "PUT",
                path,
                Some(json!({"enabled":enabled,"help_text":null})),
                jwt
            )
            .await
            .0,
            200
        );
    }
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["payment_enabled"],
        false
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn retry_imported_subscription_recovers_exact_note_and_missing_cards_atomically() {
    for state in ["RESERVED", "RELEASED"] {
        recover_imported_stock_order(state).await;
    }
}

#[cfg(feature = "legacy-postgres")]
async fn recover_imported_stock_order(state: &str) {
    let frozen = i64::from(state == "RESERVED");
    let owner = uuid::Uuid::now_v7().to_string();
    let id = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'src',1,0,0,0);
        INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us) VALUES('p','g','Plan','5',2,0,0);
        INSERT INTO legacy_pending_manifest VALUES(1,'src',0,0,0,0,0);
        INSERT INTO legacy_reset_card_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO groups(id,name,subscription_type,platform) VALUES('g','Migrated plan','subscription','openai');",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO legacy_stock_manifest VALUES(1,'src',1,1,?,0,0)")
        .bind(frozen)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_plan_stock VALUES('p',2,?)")
        .bind(frozen)
        .execute(&db)
        .await
        .unwrap();
    let mut doc = json!({"id":id,"user_id":owner,"out_trade_no":format!("sub2_{id}"),"order_type":"subscription",
        "payment_type":"alipay","status":"FAILED","paid_at":"2026-01-01T00:00:00Z","wallet_amount":0,
        "wallet_recharge_amount":0,"wallet_bonus_amount":0,"wallet_only":false,"pay_amount":5,"amount":5,
        "plan_id":"p","subscription_group_id":"g","subscription_days":30,"subscription_reset_card_count":2,
        "subscription_reset_card_validity_days":7,"__archive_v1":{"source":"src","inventory_status":state,"wallet_hold_id":null}});
    let mut tx = db.begin().await.unwrap();
    if state == "RESERVED" {
        let hold = uuid::Uuid::now_v7().to_string();
        doc["payment_type"] = "wallet".into();
        doc["pay_amount"] = 0.into();
        doc["wallet_amount"] = 5.into();
        doc["wallet_recharge_amount"] = 5.into();
        doc["wallet_only"] = true.into();
        doc["__archive_v1"]["wallet_hold_id"] = hold.clone().into();
        sqlx::query("INSERT INTO legacy_wallet_holds(id,user_id,purpose,reference_id,status,amount,bonus_amount,recharge_amount,refunded_amount,refunded_bonus_amount,refunded_recharge_amount,created_at_us,updated_at_us)
            VALUES(?,?,'subscription_order',?,'captured','5.00000000','0.00000000','5.00000000','0.00000000','0.00000000','0.00000000',1,1)")
            .bind(hold).bind(&owner).bind(&id).execute(&mut *tx).await.unwrap();
        sqlx::query("UPDATE legacy_hold_manifest SET holds=1")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_order_inventory(id,plan_id,inventory_status) VALUES(?,'p',?)")
        .bind(&id)
        .bind(state)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,notes) VALUES('sub',?,'g',100,200,?)")
        .bind(&owner).bind(format!("payment order {id}-other")).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    let path = format!("admin/payment/orders/{id}/retry");
    let retry = || api(&app, "POST", &path, None, admin["access_token"].as_str());
    assert_eq!(
        api(&app, "POST", &path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let mut sold_out_audits = 0;
    if state == "RELEASED" {
        sqlx::query("UPDATE managed_payment_plans SET stock_quantity=0 WHERE id='p'")
            .execute(&db)
            .await
            .unwrap();
        let (code, body) = retry().await;
        assert_eq!(
            (code, body["reason"].as_str()),
            (409, Some("PLAN_SOLD_OUT"))
        );
        sqlx::query("UPDATE managed_payment_plans SET stock_quantity=2 WHERE id='p'")
            .execute(&db)
            .await
            .unwrap();
        sold_out_audits = 2;
    }
    sqlx::query("UPDATE legacy_reset_card_manifest SET source_id='other'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(retry().await.0, 503);
    sqlx::query("UPDATE legacy_reset_card_manifest SET source_id='src'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE user_subscriptions SET notes=? WHERE id='sub'")
        .bind(format!("other order\r\n  payment order {id}  \r\n"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER interrupt_completion BEFORE UPDATE OF status ON payment_history_records WHEN NEW.status='COMPLETED' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END")
        .execute(&db).await.unwrap();
    assert_ne!(retry().await.0, 200);
    let rolled_back:(String,i64,i64)=sqlx::query_as("SELECT status,(SELECT count(*) FROM subscription_reset_cards),(SELECT count(*) FROM payment_history_records WHERE kind='audit' AND parent=?1) FROM current_payment_orders WHERE id=?1")
        .bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(rolled_back, ("FAILED".into(), 0, sold_out_audits + 2));
    let stock = || {
        sqlx::query_as::<_,(i64,i64,String)>("SELECT stock_quantity,stock_frozen,inventory_status FROM admin_payment_plan_catalog JOIN current_order_inventory ON plan_id=admin_payment_plan_catalog.id WHERE current_order_inventory.id=?")
        .bind(&id).fetch_one(&db)
    };
    assert_eq!(stock().await.unwrap(), (2, frozen, state.to_owned()));
    sqlx::query("DROP TRIGGER interrupt_completion")
        .execute(&db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(retry(), retry());
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [200, 400]);
    let cards:Vec<(i64,i64,i64)>=sqlx::query_as("SELECT grant_index,issued_us,expires_us FROM subscription_reset_cards WHERE source_type='payment_order' AND source_id=? ORDER BY grant_index")
        .bind(&id).fetch_all(&db).await.unwrap();
    assert_eq!(cards, [(0, 100, 604800000100), (1, 100, 604800000100)]);
    let after:(String,i64,i64)=sqlx::query_as("SELECT status,(SELECT expires_at_us FROM user_subscriptions WHERE id='sub'),(SELECT count(*) FROM payment_history_records WHERE kind='audit' AND parent=?1) FROM current_payment_orders WHERE id=?1")
        .bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(after, ("COMPLETED".into(), 200, sold_out_audits + 5));
    assert_eq!(stock().await.unwrap(), (1, 0, "CONSUMED".into()));
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn retry_paid_imported_subscription_captures_or_redebits_and_grants_once() {
    for state in ["held", "held_failure", "released", "previously_debited"] {
        first_imported_payment_grant(state).await;
    }
}

#[cfg(feature = "legacy-postgres")]
async fn first_imported_payment_grant(state: &str) {
    use sha2::{Digest, Sha256};
    let owner = uuid::Uuid::now_v7().to_string();
    let order = uuid::Uuid::now_v7().to_string();
    let hold = uuid::Uuid::now_v7().to_string();
    let capture = matches!(state, "held" | "held_failure");
    let reserved = matches!(state, "held_failure" | "released");
    let replay = state == "previously_debited";
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_wallet_history_manifest VALUES(1,'src',0,'0.00000000');
        INSERT INTO legacy_point_manifest VALUES(1,'src',0,0,'0.00000000','0.00000000');
        INSERT INTO legacy_hold_manifest VALUES(1,'src',1,0,0,0,0,0);
        INSERT INTO legacy_grant_manifest VALUES(1,'src',1,1,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'src',1,0,0,0);
        INSERT INTO legacy_stock_manifest VALUES(1,'src',0,1,0,0,0);
        INSERT INTO legacy_pending_manifest VALUES(1,'src',0,0,0,0,0);
        INSERT INTO legacy_reset_card_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO legacy_payment_config VALUES(1,'src','{}','',0,0);
        INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('plan-group','Migrated subscription','openai','subscription');")
        .execute(&mut *tx).await.unwrap();
    let zero = "0.00000000";
    let (bonus, frozen_bonus, frozen_recharge) = if capture {
        (zero, "2.00000000", "3.00000000")
    } else {
        ("1.00000000", zero, zero)
    };
    sqlx::query("UPDATE wallet_balances SET recharge_balance='2.00000000',bonus_balance=?,frozen_bonus_balance=?,frozen_recharge_balance=? WHERE user_id=?")
        .bind(bonus).bind(frozen_bonus).bind(frozen_recharge).bind(&owner).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,frozen_amount,source_type,source_id,status,created_at_us,updated_at_us)
        VALUES('grant',?,?,?,?, 'synthetic','credit',?,1,1)").bind(&owner).bind(if capture {"2.00000000"}else{bonus}).bind(bonus)
        .bind(frozen_bonus).bind(if capture {"held"}else{"active"}).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO legacy_hold_openings VALUES(?1,?2,?3,?2,?3,1)")
        .bind(&owner)
        .bind(frozen_bonus)
        .bind(frozen_recharge)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_grant_openings VALUES(?1,1,?2,?3,?2,?3,1)")
        .bind(&owner)
        .bind(bonus)
        .bind(frozen_bonus)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_wallet_holds VALUES(?,?,'subscription_order',?,?,'5.00000000','2.00000000','3.00000000','0.00000000','0.00000000','0.00000000',1,1)")
        .bind(&hold).bind(&owner).bind(&order).bind(if capture {"held"}else{"released"}).execute(&mut *tx).await.unwrap();
    if capture {
        sqlx::query("INSERT INTO legacy_hold_allocations VALUES('alloc',?,'grant','2.00000000','0.00000000',1)").bind(&hold).execute(&mut *tx).await.unwrap();
        sqlx::query("UPDATE legacy_hold_manifest SET allocations=1")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    // An unrelated order note must go through normal grant/queue selection.
    let until = if capture {
        200
    } else {
        4_000_000_000_000_000_i64
    };
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,notes) VALUES('sub',?,'plan-group',100,?,?)")
        .bind(&owner).bind(until).bind(format!("payment order {order}-other")).execute(&mut *tx).await.unwrap();
    if !capture {
        // A different queue entry blocks a fresh order, while an old queue
        // entry for this order can lack the promised card count.
        sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,blocked_by,expected_activation_us,created_at_us,updated_at_us)
            VALUES('waiting',?,'plan-group','openai',30,'payment_order',?,'PENDING','sub',?,1,1)")
            .bind(&owner).bind(if replay {order.as_str()}else{"different"}).bind(until).execute(&mut *tx).await.unwrap();
        sqlx::query("UPDATE legacy_pending_manifest SET records=1,pending=1")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    if replay {
        let digest = Sha256::digest(format!("wallet-subscription-late-debit:{order}"));
        sqlx::query(
            "INSERT INTO legacy_wallet_history VALUES('old-debit',?,'debit','-5.00000000',?,'',1)",
        )
        .bind(&owner)
        .bind(&order)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO legacy_wallet_idempotency VALUES(?,'old-debit')")
            .bind(&digest[..])
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql("INSERT INTO legacy_point_details VALUES('old-debit','subscription_late_payment',1,'-4.00000000','-1.00000000','6.00000000','2.00000000','2.00000000','1.00000000');
            UPDATE legacy_wallet_history_manifest SET records=1,amount_sum='-5.00000000';
            UPDATE legacy_point_manifest SET records=1,point_rows=2,recharge_sum='-4.00000000',bonus_sum='-1.00000000';")
            .execute(&mut *tx).await.unwrap();
    }
    let mut doc = json!({"id":order,"user_id":owner,"out_trade_no":format!("sub2_{order}"),"order_type":"subscription","status":"FAILED","paid_at":"2026-01-01T00:00:00Z",
        "payment_type":if capture {"wallet"}else{"alipay"},"wallet_only":capture,"wallet_amount":5,"wallet_bonus_amount":2,"wallet_recharge_amount":3,
        "pay_amount":if capture {0}else{3},"amount":if capture {5}else{8},"subscription_group_id":"plan-group","subscription_days":30,"subscription_reset_card_count":2,
        "subscription_reset_card_validity_days":7,"__archive_v1":{"source":"src","inventory_status":"NONE","wallet_hold_id":hold}});
    if reserved {
        doc["plan_id"] = "p".into();
        doc["__archive_v1"]["inventory_status"] = "RESERVED".into();
        sqlx::raw_sql("UPDATE legacy_stock_manifest SET plans=1,reserved=1;
            INSERT INTO legacy_plan_stock VALUES('p',2,1);
            INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us)
            VALUES('p','plan-group','Plan','5',2,0,0);").execute(&mut *tx).await.unwrap();
    }
    if state == "held_failure" {
        doc["status"] = "PAID".into();
        sqlx::query("UPDATE groups SET status='inactive' WHERE id='plan-group'")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_order_inventory(id,plan_id,inventory_status) VALUES(?,?,?)")
        .bind(&order)
        .bind(doc["plan_id"].as_str())
        .bind(doc["__archive_v1"]["inventory_status"].as_str())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let path = format!("admin/payment/orders/{order}/retry");
    let retry = || api(&app, "POST", &path, None, admin["access_token"].as_str());
    let balances = || {
        sqlx::query_as::<_,(String,String,String,String)>("SELECT recharge_balance,bonus_balance,frozen_bonus_balance,frozen_recharge_balance FROM wallet_balances WHERE user_id=?").bind(&owner).fetch_one(&db)
    };
    let before = balances().await.unwrap();
    let stock = || {
        sqlx::query_as::<_,(i64,i64,String)>("SELECT stock_quantity,stock_frozen,inventory_status
        FROM admin_payment_plan_catalog p JOIN current_order_inventory i ON p.id=i.plan_id WHERE i.id=?")
        .bind(&order).fetch_one(&db)
    };
    if state == "held_failure" {
        sqlx::query("CREATE TRIGGER reject_failed_subscription BEFORE UPDATE OF status ON payment_history_records
            WHEN NEW.status='FAILED' BEGIN SELECT RAISE(ABORT,'interrupted'); END").execute(&db).await.unwrap();
        assert_ne!(retry().await.0, 200);
        let disposition = || {
            sqlx::query_as::<_, (String, i64)>(
                "SELECT status,
            (SELECT count(*) FROM imported_subscription_wallet_events WHERE order_id=?1)
            FROM current_payment_orders WHERE id=?1",
            )
            .bind(&order)
            .fetch_one(&db)
        };
        assert_eq!(disposition().await.unwrap(), ("PAID".into(), 0));
        assert_eq!(stock().await.unwrap(), (2, 1, "RESERVED".into()));
        assert_eq!(balances().await.unwrap(), before);
        sqlx::query("DROP TRIGGER reject_failed_subscription")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(retry().await.0, 500);
        let (code, detail) = api(
            &app,
            "GET",
            &format!("admin/payment/orders/{order}"),
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 200);
        let failed = &detail["data"]["order"];
        assert_eq!(failed["status"], "FAILED");
        assert!(failed["failed_at"].is_string());
        assert!(
            failed["failed_reason"]
                .as_str()
                .unwrap()
                .contains("inactive")
        );
        let audits = detail["data"]["auditLogs"].as_array().unwrap();
        for action in ["FULFILLMENT_FAILED", "SUBSCRIPTION_WALLET_HOLD_RELEASED"] {
            assert!(audits.iter().any(|a| a["action"] == action));
        }
        sqlx::query("UPDATE groups SET status='active' WHERE id='plan-group'")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(retry().await.0, 500);
        assert_eq!(disposition().await.unwrap(), ("FAILED".into(), 1));
        assert_eq!(stock().await.unwrap(), (2, 0, "RELEASED".into()));
        assert_eq!(
            balances().await.unwrap(),
            (
                "5.00000000".into(),
                "2.00000000".into(),
                zero.into(),
                zero.into()
            )
        );
        let released:(String,String,String,String,String,i64) = sqlx::query_as("SELECT e.action,e.recharge_amount,e.bonus_amount,
            g.remaining_amount,g.frozen_amount,(SELECT count(*) FROM pending_subscriptions WHERE source_id=?1)
            FROM subscription_wallet_events e JOIN wallet_bonus_grants g USING(user_id) WHERE e.source_id=?1")
            .bind(&order).fetch_one(&db).await.unwrap();
        assert_eq!(
            released,
            (
                "release".into(),
                "3.00000000".into(),
                "2.00000000".into(),
                "2.00000000".into(),
                zero.into(),
                0
            )
        );
        return;
    }
    if replay {
        sqlx::query("UPDATE legacy_wallet_idempotency SET digest=zeroblob(32)")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(retry().await.0, 503);
        assert_eq!(balances().await.unwrap(), before);
        sqlx::query("UPDATE legacy_wallet_idempotency SET digest=?")
            .bind(&Sha256::digest(format!("wallet-subscription-late-debit:{order}"))[..])
            .execute(&db)
            .await
            .unwrap();
    }
    if state == "released" {
        let (code, body) = retry().await;
        assert_eq!(
            (code, body["reason"].as_str()),
            (409, Some("SUBSCRIPTION_PLATFORM_PENDING_EXISTS"))
        );
        assert_eq!(balances().await.unwrap(), before);
        assert_eq!(stock().await.unwrap(), (2, 0, "RELEASED".into()));
        sqlx::query("UPDATE pending_subscriptions SET status='CANCELLED' WHERE id='waiting'")
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("CREATE TRIGGER reject_completed_subscription BEFORE UPDATE OF status ON payment_history_records WHEN NEW.status='COMPLETED' BEGIN SELECT RAISE(ABORT,'interrupted'); END").execute(&db).await.unwrap();
    assert_ne!(retry().await.0, 200);
    assert_eq!(balances().await.unwrap(), before);
    let after_failure:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM imported_subscription_wallet_events),
        (SELECT count(*) FROM subscription_reset_cards),(SELECT coalesce(sum(reset_card_count),0) FROM pending_subscriptions WHERE source_id=?),
        (SELECT expires_at_us FROM user_subscriptions WHERE id='sub')").bind(&order).fetch_one(&db).await.unwrap();
    assert_eq!(after_failure, (0, 0, 0, until));
    sqlx::query("DROP TRIGGER reject_completed_subscription")
        .execute(&db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(retry(), retry());
    let mut codes = [a.0, b.0];
    codes.sort();
    assert_eq!(codes, [200, 400]);
    if reserved {
        assert_eq!(stock().await.unwrap(), (1, 0, "CONSUMED".into()));
    }
    let after = balances().await.unwrap();
    let expected = match state {
        "held" => ("2.00000000", zero, zero, zero),
        "released" => ("-2.00000000", zero, zero, zero),
        _ => ("2.00000000", "1.00000000", zero, zero),
    };
    assert_eq!(
        (
            after.0.as_str(),
            after.1.as_str(),
            after.2.as_str(),
            after.3.as_str()
        ),
        expected
    );
    let receipts:Vec<(String,String,String)>=sqlx::query_as("SELECT action,recharge_amount,bonus_amount FROM subscription_wallet_events WHERE source_id=?")
        .bind(&order).fetch_all(&db).await.unwrap();
    let expected_entries = match state {
        "held" => vec![("capture".into(), "-3.00000000".into(), "-2.00000000".into())],
        "released" => vec![("debit".into(), "-4.00000000".into(), "-1.00000000".into())],
        _ => vec![],
    };
    assert_eq!(receipts, expected_entries);
    let (status,quantity,days,blocked,cards):(String,i64,i64,Option<String>,i64)=sqlx::query_as("SELECT status,reset_card_count,reset_card_validity_days,blocked_by,
        (SELECT count(*) FROM subscription_reset_cards WHERE source_id=?1) FROM pending_subscriptions WHERE source_type='payment_order' AND source_id=?1")
        .bind(&order).fetch_one(&db).await.unwrap();
    assert_eq!((quantity, days), (2, 7));
    if capture {
        assert_eq!((status.as_str(), blocked, cards), ("ACTIVATED", None, 2));
    } else {
        assert_eq!(
            (status.as_str(), blocked.as_deref(), cards),
            ("PENDING", Some("sub"), 0)
        );
    }
    let (code, detail) = api(
        &app,
        "GET",
        &format!("admin/payment/orders/{order}"),
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(detail["data"]["order"]["status"], "COMPLETED");
    let logs = detail["data"]["auditLogs"].as_array().unwrap();
    for (action, expected) in [
        ("SUBSCRIPTION_ASSIGNED", 1),
        ("SUBSCRIPTION_SUCCESS", 1),
        ("LATE_PAYMENT_WALLET_REDEBIT", usize::from(!capture)),
    ] {
        assert_eq!(
            logs.iter()
                .filter(|entry| entry["action"] == action)
                .count(),
            expected
        );
    }
    if !capture {
        let pending:String=sqlx::query_scalar("SELECT id FROM pending_subscriptions WHERE source_type='payment_order' AND source_id=?")
            .bind(&order).fetch_one(&db).await.unwrap();
        let (code, _) = api(
            &app,
            "POST",
            &format!("subscriptions/pending/{pending}/activate-now"),
            Some(json!({"confirm_forfeit_current":true})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 200);
        let cards:i64=sqlx::query_scalar("SELECT count(*) FROM subscription_reset_cards WHERE source_id=? AND expires_us=issued_us+604800000000")
            .bind(&order).fetch_one(&db).await.unwrap();
        assert_eq!(cards, 2);
        assert_eq!(balances().await.unwrap(), after);
    }
}

#[cfg(feature = "legacy-postgres")]
async fn expired_mixed_subscription(
    dir: &tempfile::TempDir,
    db: &sqlx::SqlitePool,
    app: &Router,
    owner: &str,
    member: &str,
    paid: &std::sync::atomic::AtomicBool,
) {
    use std::{sync::atomic::Ordering, time::Duration};
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    let external = format!("delayed_{order}");
    let instance: String = sqlx::query_scalar("SELECT id FROM managed_payment_providers")
        .fetch_one(db)
        .await
        .unwrap();
    let doc = json!({"id":order,"user_id":owner,"plan_id":"expired-plan","out_trade_no":external,
        "expires_at":"2020-01-01T00:00:00Z","status":"PENDING","order_type":"subscription","payment_type":"alipay",
        "provider_key":"easypay","provider_instance_id":instance,"currency":"","wallet_only":false,"pay_amount":3,"amount":8,
        "wallet_amount":5,"wallet_bonus_amount":0,"wallet_recharge_amount":5,"subscription_group_id":"expired-group",
        "subscription_days":30,"subscription_reset_card_count":1,"subscription_reset_card_validity_days":7,
        "__archive_v1":{"source":"src","source_currency":"CNY","wallet_hold_id":"expired-hold","inventory_status":"RESERVED",
        "provider_snapshot":{"provider_key":"easypay","provider_instance_id":instance,"merchant_id":"merchant"}}});
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("UPDATE legacy_payment_order_manifest SET orders=orders+1;
        UPDATE legacy_stock_manifest SET orders=orders+1,plans=plans+1,reserved=reserved+1;
        UPDATE legacy_hold_manifest SET holds=holds+1;
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('expired-group','Expired subscriptions','openai','subscription');
        INSERT INTO legacy_plan_stock VALUES('expired-plan',2,1);
        INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us)
        VALUES('expired-plan','expired-group','Subscription',8,2,0,0);").execute(&mut *tx).await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_order_inventory(id,plan_id,inventory_status) VALUES(?,'expired-plan','RESERVED')").bind(&order).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO legacy_wallet_holds VALUES('expired-hold',?,'subscription_order',?,'held','5.00000000','0.00000000','5.00000000','0.00000000','0.00000000','0.00000000',1,1)")
        .bind(owner).bind(&order).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO legacy_hold_openings VALUES(?,'0.00000000','5.00000000','0.00000000','5.00000000',1)").bind(owner).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO legacy_grant_openings VALUES(?,0,'0.00000000','0.00000000','0.00000000','0.00000000',1)").bind(owner).execute(&mut *tx).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='2.00000000',bonus_balance='0.00000000',frozen_recharge_balance='5.00000000',frozen_bonus_balance='0.00000000' WHERE user_id=?").bind(owner).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    let recharge = imported_pending_recharge(
        &store,
        db,
        owner,
        "alipay",
        "CNY",
        json!({"provider_instance_id":instance,"merchant_id":"merchant"}),
    )
    .await;
    paid.store(false, Ordering::SeqCst);
    let worker = tokio::spawn(async move {
        easyapi::run_payment_expiry_in_zone(&store, chrono_tz::Asia::Shanghai).await;
    });
    let expired = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let expired:i64=sqlx::query_scalar("SELECT count(*) FROM current_payment_orders WHERE id IN (?,?) AND effective_status='EXPIRED'")
                .bind(&order).bind(&recharge).fetch_one(db).await.unwrap();
            if expired == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    worker.abort();
    let _ = worker.await;
    expired.expect("scheduled scan should expire both unpaid orders");
    let effects: (i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM payment_history_records WHERE kind='audit' AND parent=?1),
        (SELECT count(*) FROM payment_recharge_credits WHERE order_id=?1),
        (SELECT count(*) FROM order_wallet_releases WHERE order_id=?1)",
    )
    .bind(&recharge)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(effects, (1, 0, 0));
    let balances = || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT recharge_balance,frozen_recharge_balance FROM wallet_balances WHERE user_id=?",
        )
        .bind(owner)
        .fetch_one(db)
    };
    let stock = || {
        sqlx::query_as::<_,(i64,i64,String)>("SELECT stock_quantity,stock_frozen,inventory_status FROM current_order_inventory i JOIN current_plan_stock s ON s.id=i.plan_id WHERE i.id=?").bind(&order).fetch_one(db)
    };
    assert_eq!(
        balances().await.unwrap(),
        ("7.00000000".into(), "0.00000000".into())
    );
    assert_eq!(stock().await.unwrap(), (2, 0, "RELEASED".into()));
    paid.store(true, Ordering::SeqCst);
    let verify = || {
        api(
            app,
            "POST",
            "payment/orders/verify",
            Some(json!({"out_trade_no":external})),
            Some(member),
        )
    };
    let (first, second) = tokio::join!(verify(), verify());
    for (code, body) in [first, second] {
        assert_eq!(code, 200, "{:?}", body["reason"].as_str());
        // The other request can observe PAID before the first grant commits.
        assert!(matches!(
            body["data"]["status"].as_str(),
            Some("PAID" | "COMPLETED")
        ));
    }
    assert_eq!(verify().await.1["data"]["status"], "COMPLETED");
    assert_eq!(
        balances().await.unwrap(),
        ("2.00000000".into(), "0.00000000".into())
    );
    assert_eq!(stock().await.unwrap(), (1, 0, "CONSUMED".into()));
    let events: (i64,i64,i64,i64) = sqlx::query_as("SELECT
        (SELECT count(*) FROM order_wallet_releases WHERE order_id=?1 AND reason='expired'),
        (SELECT count(*) FROM imported_subscription_wallet_events WHERE order_id=?1 AND action='debit'),
        (SELECT count(*) FROM order_cancellations WHERE order_id=?1),
        (SELECT count(*) FROM subscription_reset_cards WHERE source_id=?1)")
        .bind(&order).fetch_one(db).await.unwrap();
    assert_eq!(events, (1, 1, 0, 1));
    let admin = login(app, "a").await;
    let (code, detail) = api(
        app,
        "GET",
        &format!("admin/payment/orders/{order}"),
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 200);
    let logs = detail["data"]["auditLogs"].as_array().unwrap();
    for action in [
        "ORDER_EXPIRED",
        "ORDER_RECOVERED",
        "ORDER_PAID",
        "LATE_PAYMENT_WALLET_REDEBIT",
        "SUBSCRIPTION_SUCCESS",
    ] {
        let matching: Vec<_> = logs.iter().filter(|row| row["action"] == action).collect();
        assert_eq!(matching.len(), 1, "{action}");
        if action == "ORDER_EXPIRED" {
            assert_eq!(matching[0]["operator"], "system");
        }
    }
}
