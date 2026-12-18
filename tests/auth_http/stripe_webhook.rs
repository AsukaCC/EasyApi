use super::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;

async fn deliver(app: &Router, body: &Value, secret: &str, timestamp: i64) -> (u16, Vec<u8>) {
    let raw = body.to_string();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(format!("{timestamp}.{raw}").as_bytes());
    let signature = hex::encode(mac.finalize().into_bytes());
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/payment/webhook/stripe")
                .header(
                    "stripe-signature",
                    format!("t={timestamp},v1=invalid,v1={signature}"),
                )
                .body(Body::from(raw))
                .unwrap(),
        )
        .await
        .unwrap();
    (
        response.status().as_u16(),
        to_bytes(response.into_body(), 1024).await.unwrap().to_vec(),
    )
}

#[tokio::test]
async fn stripe_recovers_an_archived_yen_subscription_after_interrupted_grant() {
    use super::payment_config::{assert_restored_subscription, imported_cancelled_subscription};
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, &owner).await;
    let secret = uuid::Uuid::now_v7().to_string();
    let cfg = json!({"provider_key":"stripe","name":"Stripe","enabled":true,"config":{"secretKey":uuid::Uuid::now_v7(),"webhookSecret":secret}});
    let (code, provider) = api(
        &app,
        "POST",
        "admin/payment/providers",
        Some(cfg),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 201);
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let snapshot = json!({"provider_key":"stripe","provider_instance_id":provider["data"]["id"],"currency":"JPY"});
    let id =
        imported_cancelled_subscription(&store, &db, &owner, "card", snapshot, Some(123)).await;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let mut event = json!({"object":"event","api_version":"2026-03-25.dahlia","type":"payment_intent.succeeded",
        "data":{"object":{"id":"pi_imported","amount":300,"currency":"jpy","metadata":{"orderId":id}}}});
    assert_eq!(deliver(&app, &event, &secret, now).await.0, 500);
    event["data"]["object"]["amount"] = 3.into();
    assert_eq!(deliver(&app, &event, "wrong", now).await.0, 400);
    let path = format!("admin/payment/orders/{id}");
    assert_eq!(
        api(&app, "GET", &path, None, admin["access_token"].as_str())
            .await
            .0,
        404
    );
    sqlx::query("CREATE TRIGGER interrupt_rights BEFORE UPDATE OF status ON payment_history_records WHEN NEW.status='COMPLETED' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END").execute(&db).await.unwrap();
    assert_eq!(deliver(&app, &event, &secret, now).await.0, 500);
    assert_eq!(
        api(&app, "GET", &path, None, admin["access_token"].as_str())
            .await
            .1["data"]["order"]["status"],
        "PAID"
    );
    sqlx::query("DROP TRIGGER interrupt_rights")
        .execute(&db)
        .await
        .unwrap();
    let (status, order) = api(
        &app,
        "POST",
        "payment/orders/verify",
        Some(json!({"out_trade_no":id})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(order["data"]["currency"], "");
    assert_eq!(order["data"]["status"], "COMPLETED");
    assert_eq!(deliver(&app, &event, &secret, now).await.0, 200);
    assert_restored_subscription(&app, &db, &id, admin["access_token"].as_str(), false).await;
    let balance = super::payment_config::imported_pending_recharge(
        &store,
        &db,
        &owner,
        "card",
        "JPY",
        json!({"provider_instance_id":provider["data"]["id"]}),
    )
    .await;
    event["data"]["object"]["metadata"]["orderId"] = json!(balance);
    event["data"]["object"]["id"] = "pi_balance".into();
    event["data"]["object"]["amount"] = 300.into();
    assert_eq!(deliver(&app, &event, &secret, now).await.0, 500);
    event["data"]["object"]["amount"] = 3.into();
    let (a, b) = tokio::join!(
        deliver(&app, &event, &secret, now),
        deliver(&app, &event, &secret, now)
    );
    assert_eq!((a.0, b.0), (200, 200));
    event["data"]["object"]["id"] = "pi_different".into();
    assert_eq!(deliver(&app, &event, &secret, now).await.0, 500);
    super::payment_config::assert_received_recharge(
        &app,
        &db,
        admin["access_token"].as_str(),
        &balance,
        "pi_balance",
        "3",
    )
    .await;
}

#[tokio::test]
async fn stripe_callback_recovers_missing_receipt_and_credits_once() {
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let mut event = json!({"object":"event","api_version":"2026-03-25.dahlia","type":"payment_intent.succeeded",
        "data":{"object":{"id":"pi_synthetic","amount":1025,"currency":"cny","metadata":{"orderId":"sub2_callback"}}}});
    let secret = uuid::Uuid::now_v7().to_string();
    let other = uuid::Uuid::now_v7().to_string();
    let ack = (200, Vec::new());
    let invalid = (400, b"verify failed".to_vec());
    let failed = (500, b"handle failed".to_vec());
    assert_eq!(deliver(&app, &event, &secret, now).await, ack);
    let mut instance = Value::Null;
    for key in [&other, &secret] {
        let form = json!({"provider_key":"stripe","name":"Test","enabled":true,"refund_enabled":true,"allow_user_refund":true,
            "config":{"secretKey":uuid::Uuid::now_v7(),"webhookSecret":key}});
        let (status, receipt) = api(
            &app,
            "POST",
            "admin/payment/providers",
            Some(form),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 201);
        instance = receipt["data"]["id"].clone();
    }
    assert_eq!(deliver(&app, &event, "invalid", now).await, invalid);
    assert_eq!(deliver(&app, &event, &secret, now - 301).await, invalid);
    assert_eq!(deliver(&app, &event, &secret, now).await, ack);
    let id = uuid::Uuid::now_v7().to_string();
    let doc = json!({"id":id,"user_id":owner,"out_trade_no":"sub2_callback","provider_key":"stripe","currency":"CNY",
        "status":"PENDING","order_type":"balance","provider_instance_id":instance,"payment_type":"stripe","amount":10,
        "base_points":10,"bonus_points":0,"credited_points":10,"principal_amount":10,"pay_amount":10.25,
        "__archive_v1":{"provider_snapshot":{"provider_key":"stripe","provider_instance_id":instance,"currency":"CNY"},"stripe_intent_form":"amount=1025"}});
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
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
    sqlx::query("INSERT INTO order_cancellations(id,order_id,source_id,actor_id,actor_kind,created_us,created_at) VALUES(?,?,'native',?,'user',1,'2026-01-01T00:00:00Z')")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&id).bind(&owner).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(deliver(&app, &event, &other, now).await, failed);
    event["data"]["object"]["amount"] = 1000.into();
    assert_eq!(deliver(&app, &event, &secret, now).await, failed);
    event["data"]["object"]["amount"] = 1025.into();
    event["type"] = "payment_intent.payment_failed".into();
    assert_eq!(deliver(&app, &event, &secret, now).await, ack);
    let status: String =
        sqlx::query_scalar("SELECT effective_status FROM current_payment_orders WHERE id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(status, "CANCELLED");
    event["type"] = "payment_intent.succeeded".into();
    let (a, b) = tokio::join!(
        deliver(&app, &event, &secret, now),
        deliver(&app, &event, &secret, now)
    );
    assert_eq!(a, ack);
    assert_eq!(b, ack);
    event["data"]["object"]["id"] = "pi_other".into();
    assert_eq!(deliver(&app, &event, &secret, now).await, failed);
    let state:(String,i64,i64) = sqlx::query_as("SELECT effective_status,(SELECT count(*) FROM payment_recharge_credits WHERE order_id=?1),(SELECT count(*) FROM order_cancellations WHERE order_id=?1) FROM current_payment_orders WHERE id=?1")
        .bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(state, ("COMPLETED".into(), 1, 1));

    let member = login(&app, &owner).await;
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
    let jwt = member["access_token"].as_str();
    let quote = format!("payment/orders/{id}/refund-quote?principal_amount=4.00");
    let (status, body) = api(&app, "GET", &quote, None, jwt).await;
    assert_eq!(status, 200);
    let quoted = &body["data"];
    assert_eq!(quoted["principal_amount"].as_f64(), Some(4.0));
    assert_eq!(quoted["refund_fee_amount"].as_f64(), Some(0.12));
    assert_eq!(quoted["gateway_amount"].as_f64(), Some(3.88));
    assert_eq!(quoted["points_to_hold"].as_f64(), Some(4.0));
    assert_eq!(quoted["self_service_eligible"], true);
    sqlx::query(
        "UPDATE panel_settings SET support_tickets_enabled=1,support_tickets_user_visible=1",
    )
    .execute(&db)
    .await
    .unwrap();
    let ticket = json!({"category":"REFUND","order_id":id,"message":"refund request"});
    assert_eq!(
        api(
            &app,
            "POST",
            "tickets",
            Some(ticket.clone()),
            admin["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let provider_path = format!("admin/payment/providers/{}", instance.as_str().unwrap());
    let admin_request =
        json!({"order_id":id,"approved_principal_amount":4,"message":"refund review"});
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/tickets",
            Some(admin_request.clone()),
            jwt
        )
        .await
        .0,
        403
    );
    let balance: String =
        sqlx::query_scalar("SELECT recharge_balance FROM wallet_balances WHERE user_id=?")
            .bind(&owner)
            .fetch_one(&db)
            .await
            .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000' WHERE user_id=?")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    let (code, failed_auto) = api(&app, "POST", "tickets", Some(ticket.clone()), jwt).await;
    assert_eq!(code, 200);
    let failed_id = failed_auto["data"]["ticket"]["id"].as_str().unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/tickets",
            Some(admin_request.clone()),
            admin["access_token"].as_str()
        )
        .await
        .0,
        409
    );
    assert_eq!(failed_auto["data"]["ticket"]["status"], "PENDING_ADMIN");
    assert_eq!(
        failed_auto["data"]["messages"][1]["event_type"],
        "REFUND_AUTO_FAILED"
    );
    let failed_review = format!("admin/tickets/{failed_id}/refund/review");
    for decision in [
        json!({"decision":"APPROVE","approved_principal_amount":4}),
        json!({"decision":"RETRY"}),
    ] {
        let (code, response) = api(
            &app,
            "POST",
            &failed_review,
            Some(decision),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 400);
        assert_eq!(response["reason"], "NO_REFUNDABLE_AMOUNT");
    }
    let failed_detail = api(
        &app,
        "GET",
        &format!("admin/tickets/{failed_id}"),
        None,
        admin["access_token"].as_str(),
    )
    .await
    .1;
    assert_eq!(
        failed_detail["data"]["permissions"]["can_retry_refund"],
        true
    );
    assert_eq!(
        failed_detail["data"]["ticket"]["approved_principal_amount"],
        4
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &failed_review,
            Some(json!({"decision":"REJECT"})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let (code, result) = api(
        &app,
        "POST",
        "admin/tickets",
        Some(admin_request),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(result["reason"], "NO_REFUNDABLE_AMOUNT");
    let admin_id:String=sqlx::query_scalar("SELECT id FROM support_tickets WHERE order_id=? AND document->>'origin'='ADMIN' AND user_id=? AND status='PENDING_ADMIN'").bind(&id).bind(&owner).fetch_one(&db).await.unwrap();
    let admin_ticket = api(&app, "GET", &format!("tickets/{admin_id}"), None, jwt)
        .await
        .1;
    assert_eq!(admin_ticket["data"]["messages"][0]["author_role"], "ADMIN");
    assert_eq!(
        admin_ticket["data"]["ticket"]["approved_principal_amount"],
        4
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("admin/tickets/{admin_id}/refund/review"),
            Some(json!({"decision":"REJECT"})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE wallet_balances SET recharge_balance=? WHERE user_id=?")
        .bind(&balance)
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            &provider_path,
            Some(json!({"allow_user_refund":false})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let (code, created) = api(&app, "POST", "tickets", Some(ticket.clone()), jwt).await;
    assert_eq!(code, 200);
    let detail = &created["data"];
    assert_eq!(
        detail["ticket"]["title"],
        format!("Refund request for order #{id}")
    );
    assert_eq!(detail["ticket"]["refund_decision"], "PENDING");
    assert_eq!(detail["messages"][0]["body"], "refund request");
    let (code, conflict) = api(&app, "POST", "tickets", Some(ticket), jwt).await;
    assert_eq!(code, 409);
    assert_eq!(conflict["reason"], "ACTIVE_REFUND_TICKET_EXISTS");
    let ticket_id = detail["ticket"]["id"].as_str().unwrap();
    let review_path = format!("admin/tickets/{ticket_id}/refund/review");
    let reject = json!({"decision":" reject ","message":"  request denied  "});
    assert_eq!(
        api(&app, "POST", &review_path, Some(reject.clone()), jwt)
            .await
            .0,
        403
    );
    for (input, reason) in [
        (
            json!({"decision":"APPROVE","approved_principal_amount":0.001}),
            "INVALID_REFUND_DECISION",
        ),
        (json!({"decision":"RETRY"}), "REFUND_RETRY_NOT_ALLOWED"),
    ] {
        let (code, err) = api(
            &app,
            "POST",
            &review_path,
            Some(input),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 400);
        assert_eq!(err["reason"], reason);
    }
    let admin_jwt = admin["access_token"].as_str();
    assert_eq!(
        api(
            &app,
            "PUT",
            &provider_path,
            Some(json!({"refund_enabled":false})),
            admin_jwt
        )
        .await
        .0,
        200
    );
    for decision in [
        json!({"decision":"APPROVE","approved_principal_amount":1.25}),
        json!({"decision":"RETRY","approved_principal_amount":3}),
    ] {
        let (code, error) = api(&app, "POST", &review_path, Some(decision), admin_jwt).await;
        assert_eq!(code, 403);
        assert_eq!(error["reason"], "REFUND_DISABLED");
    }
    let path = format!("admin/tickets/{ticket_id}");
    let (code, saved) = api(&app, "GET", &path, None, admin_jwt).await;
    assert_eq!(code, 200);
    let saved = &saved["data"];
    assert_eq!(saved["ticket"]["status"], "PENDING_ADMIN");
    assert_eq!(saved["ticket"]["approved_principal_amount"], 1.25);
    assert_eq!(saved["ticket"]["refund_decision"], "APPROVED");
    assert_eq!(saved["permissions"]["can_retry_refund"], true);
    assert_eq!(saved["messages"].as_array().unwrap().len(), 1);
    assert_eq!(
        api(
            &app,
            "PUT",
            &provider_path,
            Some(json!({"refund_enabled":true})),
            admin_jwt
        )
        .await
        .0,
        200
    );
    let (code, rejected) = api(
        &app,
        "POST",
        &review_path,
        Some(reject),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(rejected["data"]["ticket"]["status"], "RESOLVED");
    assert_eq!(rejected["data"]["ticket"]["refund_decision"], "REJECTED");
    assert!(rejected["data"].get("refund").is_none());
    let detail = api(&app, "GET", &format!("tickets/{ticket_id}"), None, jwt)
        .await
        .1;
    let timeline = &detail["data"]["messages"];
    assert_eq!(timeline[1]["body"], "request denied");
    assert_eq!(timeline[2]["event_type"], "REFUND_REJECTED");
    assert_eq!(detail["data"]["ticket"]["reviewer_id"], admin["user"]["id"]);
    assert_eq!(
        api(&app, "GET", &quote, None, admin["access_token"].as_str())
            .await
            .0,
        403
    );
    for prefix in ["", "admin/"] {
        let second = uuid::Uuid::now_v7().to_string();
        let trade = format!("sub2_{second}");
        let mut local = doc.clone();
        local["id"] = json!(second);
        local["out_trade_no"] = json!(trade);
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &local, 2, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let path = format!("{prefix}payment/orders/{second}");
        let cancel = format!("{path}/cancel");
        let token = if prefix.is_empty() {
            jwt
        } else {
            admin["access_token"].as_str()
        };
        if prefix.is_empty() {
            assert_eq!(
                api(&app, "POST", &cancel, None, admin["access_token"].as_str())
                    .await
                    .0,
                403
            );
        }
        let (code, reply) = api(&app, "POST", &cancel, None, token).await;
        assert_eq!(code, 200);
        assert_eq!(reply["data"]["message"], "cancelled");
        assert_eq!(api(&app, "POST", &cancel, None, token).await.0, 400);
        assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 200);
        assert_eq!(api(&app, "GET", &path, None, token).await.0, 404);
        event["data"]["object"]["metadata"]["orderId"] = json!(trade);
        event["data"]["object"]["id"] = json!(format!("pi_{}", second.replace('-', "")));
        assert_eq!(deliver(&app, &event, &other, now).await, failed);
        assert_eq!(api(&app, "GET", &path, None, token).await.0, 404);
        assert_eq!(deliver(&app, &event, &secret, now).await, ack);
        assert_eq!(deliver(&app, &event, &secret, now).await, ack);
        assert_eq!(api(&app, "GET", &path, None, token).await.0, 200);
        let admin_path = format!("admin/payment/orders/{second}");
        let (_, detail) = api(
            &app,
            "GET",
            &admin_path,
            None,
            admin["access_token"].as_str(),
        )
        .await;
        let logs = detail["data"]["auditLogs"].as_array().unwrap();
        let actor = if prefix.is_empty() {
            format!("user:{owner}")
        } else {
            "admin".into()
        };
        for action in [
            "ORDER_CANCELLED",
            "ORDER_ARCHIVED",
            "ORDER_RECOVERED",
            "ORDER_PAID",
        ] {
            let selected: Vec<_> = logs
                .iter()
                .filter(|entry| entry["action"] == action)
                .collect();
            assert_eq!(selected.len(), 1);
            if matches!(action, "ORDER_CANCELLED" | "ORDER_ARCHIVED") {
                assert_eq!(selected[0]["operator"], actor);
            }
        }
        let totals:(String,i64,i64)=sqlx::query_as("SELECT effective_status,(SELECT count(*) FROM payment_recharge_credits WHERE order_id=?1),(SELECT count(*) FROM payment_order_archives WHERE order_id=?1) FROM current_payment_orders WHERE id=?1")
            .bind(second).fetch_one(&db).await.unwrap();
        assert_eq!(totals, ("COMPLETED".into(), 1, 1));
    }
    let mut missing_trade = doc.clone();
    let missing_id = uuid::Uuid::now_v7().to_string();
    missing_trade["id"] = json!(missing_id);
    missing_trade["out_trade_no"] = "sub2_no_trade".into();
    missing_trade["status"] = "COMPLETED".into();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &missing_trade, 2, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (code, result) = api(
        &app,
        "POST",
        "admin/tickets",
        Some(json!({"order_id":missing_id,
        "approved_principal_amount":1.25,"message":"synthetic missing trade"})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 200);
    let refund = &result["data"]["refund"];
    assert_eq!(refund["status"], "FAILED");
    assert_eq!(refund["error_code"], "MISSING_TRADE_NO");
    assert_eq!(refund["principal_amount"], 1.25);
    let ticket_id = result["data"]["ticket"]["id"].as_str().unwrap();
    let (_, detail) = api(&app, "GET", &format!("tickets/{ticket_id}"), None, jwt).await;
    assert_eq!(detail["data"]["refund"], *refund);
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM refund_wallet_events WHERE source_id=? ORDER BY action",
    )
    .bind(refund["id"].as_str())
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(actions, ["hold", "release"]);
    let query = format!("admin/payment/orders/{missing_id}/refund/query");
    assert_eq!(api(&app, "POST", &query, None, jwt).await.0, 403);
    let (code, none) = api(&app, "POST", &query, None, admin["access_token"].as_str()).await;
    assert_eq!(code, 404);
    assert_eq!(none["reason"], "PENDING_REFUND_NOT_FOUND");
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/payment/orders/bad-id/refund/query",
            None,
            admin["access_token"].as_str()
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            &provider_path,
            Some(json!({"allow_user_refund":true})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    let mut auto_order = missing_trade.clone();
    let auto_id = uuid::Uuid::now_v7().to_string();
    auto_order["id"] = json!(auto_id);
    auto_order["completed_at"] = "2025-01-01T00:00:00Z".into();
    auto_order["out_trade_no"] = "sub2_auto_missing_trade".into();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &auto_order, 4, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (code, auto) = api(
        &app,
        "POST",
        "tickets",
        Some(json!({"order_id":auto_id,"category":"REFUND","message":"self service fixture"})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(auto["data"]["refund"]["source"], "SELF_SERVICE");
    assert_eq!(auto["data"]["refund"]["error_code"], "MISSING_TRADE_NO");
    assert_eq!(auto["data"]["refund"]["reason"], "self service fixture");
    assert_eq!(auto["data"]["ticket"]["refund_decision"], "APPROVED");
    assert!(auto["data"]["ticket"]["reviewer_id"].is_null());
    assert_eq!(auto["data"]["messages"][1]["event_type"], "REFUND_FAILED");
    let (code, provider) = api(&app,"POST","admin/payment/providers",Some(json!({
        "provider_key":"easypay","name":"fixture","enabled":false,"refund_enabled":true,
        "config":{"pid":"merchant-demo","pkey":"fixture","notifyUrl":"https://example.invalid/notify",
            "returnUrl":"https://example.invalid/return","apiBase":"https://example.invalid"}
    })),admin["access_token"].as_str()).await;
    assert_eq!(code, 201);
    let provider_id = &provider["data"]["id"];
    for (pid, reason) in [
        ("MERCHANT-DEMO", "REFUND_RECOVERY_UNSUPPORTED"),
        ("different", "PROVIDER_METADATA_MISMATCH"),
    ] {
        let id = uuid::Uuid::now_v7().to_string();
        let mut order = missing_trade.clone();
        order["id"] = json!(id);
        order["payment_type"] = "alipay".into();
        // The migrated column describes a different channel. Only the
        // explicitly bound instance determines the refund transport.
        order["provider_key"] = "wxpay".into();
        order["out_trade_no"] = json!(format!("sub2_{id}"));
        order["payment_trade_no"] = json!(format!("ep_{id}"));
        order["provider_instance_id"] = json!(format!(
            " {} ",
            provider_id.as_str().unwrap().to_ascii_uppercase()
        ));
        order["__archive_v1"] = json!({"provider_snapshot":{"merchant_id":pid}});
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &order, 3, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (code, result) = api(
            &app,
            "POST",
            "admin/tickets",
            Some(json!({"order_id":id,"approved_principal_amount":1,"message":"fixture"})),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(result["data"]["refund"]["status"], "FAILED");
        assert_eq!(result["data"]["refund"]["error_code"], reason);
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM refund_wallet_events WHERE source_id=? AND action='release'",
        )
        .bind(result["data"]["refund"]["id"].as_str())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(count, 1);
    }
    for snapshot in [
        json!({}),
        json!({"provider_instance_id":provider_id,"provider_key":"stripe"}),
        json!({"provider_instance_id":instance,"provider_key":"easypay"}),
    ] {
        let id = uuid::Uuid::now_v7().to_string();
        let mut order = missing_trade.clone();
        order["id"] = json!(id);
        order["out_trade_no"] = json!(format!("sub2_{id}"));
        order["provider_key"] = "easypay".into();
        order["provider_instance_id"] = if snapshot == json!({}) {
            Value::Null
        } else {
            provider_id.clone()
        };
        order["__archive_v1"] = json!({"provider_snapshot":snapshot});
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &order, 3, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (code, denied) = api(
            &app,
            "GET",
            &format!("payment/orders/{id}/refund-quote"),
            None,
            jwt,
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(denied["reason"], "REFUND_DISABLED");
    }
    changed_alipay_instance_after_approval(
        &app,
        &store,
        &db,
        admin["access_token"].as_str(),
        &missing_trade,
    )
    .await;
}

#[cfg(feature = "legacy-postgres")]
async fn changed_alipay_instance_after_approval(
    app: &Router,
    store: &easyapi::Store,
    db: &sqlx::SqlitePool,
    token: Option<&str>,
    template: &Value,
) {
    let (code, provider) = api(
        app,
        "POST",
        "admin/payment/providers",
        Some(json!({
            "provider_key":"alipay","name":"fixture","enabled":false,"refund_enabled":true,
            "config":{"appId":"changed","privateKey":"synthetic"}
        })),
        token,
    )
    .await;
    assert_eq!(code, 201);
    let instance = provider["data"]["id"].as_str().unwrap();
    sqlx::query("CREATE TABLE fixture_changed_provider AS SELECT id,envelope FROM managed_payment_providers WHERE id=?")
        .bind(instance).execute(db).await.unwrap();
    let path = format!("admin/payment/providers/{instance}");
    let (code, _) = api(
        app,
        "PUT",
        &path,
        Some(json!({"config":{"appId":"original"}})),
        token,
    )
    .await;
    assert_eq!(code, 200);
    // Install the second version after approval has sealed the refund, before the worker claims it.
    sqlx::query("CREATE TRIGGER fixture_change_at_approval AFTER INSERT ON ticket_payment_refunds
        BEGIN UPDATE managed_payment_providers SET envelope=(SELECT envelope FROM fixture_changed_provider)
        WHERE id=(SELECT id FROM fixture_changed_provider); END").execute(db).await.unwrap();
    for change_before_submission in [true, false] {
        if !change_before_submission {
            sqlx::query("DROP TRIGGER fixture_change_at_approval")
                .execute(db)
                .await
                .unwrap();
            let (code, _) = api(
                app,
                "PUT",
                &path,
                Some(json!({"config":{"appId":"original"}})),
                token,
            )
            .await;
            assert_eq!(code, 200);
        }
        let order_id = uuid::Uuid::now_v7().to_string();
        let mut order = template.clone();
        order["id"] = json!(order_id);
        order["payment_type"] = "alipay".into();
        order["provider_key"] = "alipay".into();
        order["provider_instance_id"] = instance.into();
        order["out_trade_no"] = json!(format!("sub2_{order_id}"));
        order["payment_trade_no"] = json!(format!("trade_{order_id}"));
        order["__archive_v1"] =
            json!({"provider_snapshot":{"provider_key":"alipay","merchant_app_id":"original"}});
        let mut tx = db.begin().await.unwrap();
        store
            .import_payment_history_record(&mut tx, "order", &order, 5, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (code, body) = api(
            app,
            "POST",
            "admin/tickets",
            Some(json!({
                "order_id":order_id,"approved_principal_amount":1,"message":"review"
            })),
            token,
        )
        .await;
        assert_eq!(code, 200);
        let refund = &body["data"]["refund"];
        if change_before_submission {
            assert_eq!(refund["status"], "FAILED");
            assert_eq!(refund["error_code"], "PROVIDER_METADATA_MISMATCH");
            assert_eq!(body["data"]["ticket"]["status"], "PENDING_ADMIN");
        } else {
            // The synthetic private key cannot sign a request. No live credentials or requests are involved.
            assert_eq!(refund["status"], "PENDING");
            assert_eq!(refund["error_code"], "PROVIDER_SUBMISSION_UNCERTAIN");
            sqlx::query("UPDATE managed_payment_providers SET envelope=(SELECT envelope FROM fixture_changed_provider) WHERE id=?")
                .bind(instance).execute(db).await.unwrap();
            let path = format!("admin/payment/orders/{order_id}/refund/query");
            for _ in 0..2 {
                let (code, body) = api(app, "POST", &path, None, token).await;
                assert_eq!(code, 503);
                assert_eq!(body["reason"], "REFUND_RECONCILIATION_UNAVAILABLE");
            }
        }
        let (settlement, releases, order_status): (Option<String>,i64,String) = sqlx::query_as(
            "SELECT r.settlement,(SELECT count(*) FROM refund_wallet_events WHERE source_id=r.refund_id AND action='release'),o.effective_status
            FROM refund_fund_reservations r JOIN current_payment_orders o ON o.id=r.order_id WHERE r.refund_id=?"
        ).bind(refund["id"].as_str()).fetch_one(db).await.unwrap();
        if change_before_submission {
            assert_eq!(
                (settlement, releases, order_status),
                (Some("release".into()), 1, "REFUND_FAILED".into())
            );
        } else {
            assert_eq!(
                (settlement, releases, order_status),
                (None, 0, "REFUND_PENDING".into())
            );
        }
    }
}
