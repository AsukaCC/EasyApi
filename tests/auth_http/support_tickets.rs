use super::*;

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn pending_easypay_refund_remains_open_when_provider_cannot_query() {
    let user = uuid::Uuid::now_v7().to_string();
    let order = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &user).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let (code, provider) = api(&app, "POST", "admin/payment/providers", Some(json!({
        "provider_key":"easypay", "name":"original", "enabled":false, "refund_enabled":true,
        "config":{"pid":"merchant-demo","pkey":"fixture","notifyUrl":"https://example.invalid/notify",
            "returnUrl":"https://example.invalid/return","apiBase":"https://example.invalid"}
    })), token).await;
    assert_eq!(code, 201);
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(
            &mut tx,
            "order",
            &json!({"id":order,"user_id":user,
        "status":"REFUND_PENDING","order_type":"balance","payment_type":"alipay",
        "provider_instance_id":provider["data"]["id"]}),
            1,
            None,
        )
        .await
        .unwrap();
    let ticket = json!({"id":"ticket","user_id":user,"order_id":order,"category":"REFUND","status":"IN_PROGRESS","refund_id":"pending"});
    sqlx::query("INSERT INTO support_tickets(id,document,updated_us) VALUES('ticket',?,1)")
        .bind(ticket.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_payment_refunds VALUES('pending',?,?,'ticket',NULL,'TICKET','PENDING','CNY','2','2','0','0','0','2','0','0','0','0','2','0','0','0','0','0',1,NULL,1,1,NULL)")
        .bind(&order).bind(&user).execute(&mut *tx).await.unwrap();
    let recovery = json!({"id":"pending","order_id":order,"user_id":user,"reason":"fixture","provider_request_id":"original"});
    let mut invalid = recovery.clone();
    invalid["provider_attempt"] = json!({"until_us":i64::MAX, "in_flight":true});
    assert!(
        store
            .import_refund_recovery_record(&mut tx, &invalid)
            .await
            .is_err()
    );
    store
        .import_refund_recovery_record(&mut tx, &recovery)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (path, body) in [
        (format!("admin/payment/orders/{order}/refund/query"), None),
        (
            "admin/tickets/ticket/status".into(),
            Some(json!({"status":"CLOSED","message":"review"})),
        ),
    ] {
        let (code, reply) = api(&app, "POST", &path, body, token).await;
        assert_eq!(code, 400);
        assert_eq!(reply["reason"], "REFUND_QUERY_UNSUPPORTED");
    }
    let state: (String, String, String) = sqlx::query_as(
        "SELECT o.effective_status,r.status,t.document->>'status'
        FROM current_payment_orders o JOIN legacy_payment_refunds r ON r.order_id=o.id
        JOIN support_tickets t ON t.id=r.ticket_id WHERE o.id=?",
    )
    .bind(&order)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        state,
        (
            "REFUND_PENDING".into(),
            "PENDING".into(),
            "IN_PROGRESS".into()
        )
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn official_refund_configuration_errors_only_release_unsubmitted_refunds() {
    let user = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &user).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();

    sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000',frozen_recharge_balance='12.00000000' WHERE user_id=?")
        .bind(&user).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_hold_openings VALUES(?,'0.00000000','12.00000000','0.00000000','12.00000000',1)")
        .bind(&user).execute(&db).await.unwrap();

    for (channel, config, snapshot, expected) in [
        (
            "alipay",
            json!({"appId":"current","privateKey":"synthetic"}),
            json!({"merchant_app_id":"original"}),
            "PROVIDER_METADATA_MISMATCH",
        ),
        (
            "wxpay",
            json!({"appId":"current"}),
            json!({}),
            "PROVIDER_UNAVAILABLE",
        ),
        (
            "airwallex",
            json!({"clientId":"test","apiKey":"synthetic","webhookSecret":"synthetic","apiBase":"https://api-demo.airwallex.com"}),
            json!({"currency":"USD"}),
            "PROVIDER_METADATA_MISMATCH",
        ),
    ] {
        let (status, provider) = api(&app, "POST", "admin/payment/providers", Some(json!({
            "provider_key":channel,"name":channel,"enabled":false,"refund_enabled":true,"config":config
        })), token).await;
        assert_eq!(status, 201);
        for state in ["RESERVED", "PENDING"] {
            let order = uuid::Uuid::now_v7().to_string();
            let refund = format!("refund-{channel}-{state}");
            let ticket = format!("ticket-{channel}-{state}");
            let order_state = if state == "PENDING" {
                "REFUND_PENDING"
            } else {
                "REFUNDING"
            };
            let mut tx = db.begin().await.unwrap();
            store.import_payment_history_record(&mut tx,"order",&json!({
                "id":order,"user_id":user,"status":order_state,"order_type":"balance","payment_type":channel,
                "payment_trade_no":refund,"out_trade_no":order,"currency":"CNY",
                "provider_instance_id":provider["data"]["id"],"__archive_v1":{"provider_snapshot":snapshot}
            }),1,None).await.unwrap();
            let doc = json!({"id":ticket,"user_id":user,"order_id":order,"category":"REFUND","status":"IN_PROGRESS","refund_id":refund});
            sqlx::query("INSERT INTO support_tickets(id,document,updated_us) VALUES(?,?,1)")
                .bind(&ticket)
                .bind(doc.to_string())
                .execute(&mut *tx)
                .await
                .unwrap();
            let hold = format!("hold-{refund}");
            sqlx::query("INSERT INTO legacy_wallet_holds VALUES(?,?,'payment_refund',?,'held','2.00000000','0.00000000','2.00000000','0.00000000','0.00000000','0.00000000',1,1)")
                .bind(&hold).bind(&user).bind(&refund).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO legacy_payment_refunds VALUES(?,?,?,?,?,'TICKET',?,'CNY','2','2','0','0','0','2','2.00000000','0.00000000','0.00000000','0.00000000','2','0','0','2.00000000','0.00000000','0.00000000',?,NULL,1,1,NULL)")
                .bind(&refund).bind(&order).bind(&user).bind(&ticket).bind(&hold).bind(state).bind((state=="PENDING").then_some(1_i64))
                .execute(&mut *tx).await.unwrap();
            store.import_refund_recovery_record(&mut tx,&json!({"id":refund,"order_id":order,"user_id":user,"reason":"fixture","provider_request_id":"synthetic-request"})).await.unwrap();
            tx.commit().await.unwrap();

            let path = format!("admin/tickets/{ticket}/status");
            let (code, result) = api(
                &app,
                "POST",
                &path,
                Some(json!({"status":"CLOSED","message":"review"})),
                token,
            )
            .await;
            if state == "RESERVED" {
                assert_eq!(code, 200, "{} {}", result["reason"], result["message"]);
                assert_eq!(result["data"]["refund"]["status"], "FAILED");
                assert_eq!(result["data"]["refund"]["error_code"], expected);
            } else {
                assert_eq!(code, 503);
                let current: (String,String,i64) = sqlx::query_as("SELECT t.document->>'status',r.status,r.updated_at_us FROM support_tickets t JOIN legacy_payment_refunds r ON t.id=r.ticket_id WHERE t.id=?")
                    .bind(ticket).fetch_one(&db).await.unwrap();
                assert_eq!(current, ("IN_PROGRESS".into(), "PENDING".into(), 1));
            }
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM imported_refund_settlements WHERE hold_id=? AND action='release'")
                .bind(hold).fetch_one(&db).await.unwrap();
            assert_eq!(count, i64::from(state == "RESERVED"));
        }
    }
    let balances: (String, String) = sqlx::query_as(
        "SELECT recharge_balance,frozen_recharge_balance FROM wallet_balances WHERE user_id=?",
    )
    .bind(user)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(balances, ("6.00000000".into(), "6.00000000".into()));
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn closing_ticket_reconciles_its_reserved_imported_refund_first() {
    let user = uuid::Uuid::now_v7().to_string();
    let order = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &user).await;
    let admin = login(&app, "a").await;
    let member = login(&app, &user).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let ticket = json!({"id":"ticket","user_id":user,"order_id":order,"category":"REFUND","status":"IN_PROGRESS","refund_id":"reserved"});
    sqlx::query("INSERT INTO support_tickets(id,document,updated_us) VALUES('ticket',?,1)")
        .bind(ticket.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    store.import_payment_history_record(&mut tx,"order",&json!({"id":order,"user_id":user,"status":"REFUNDING","order_type":"balance","payment_type":"stripe"}),1,None).await.unwrap();
    sqlx::query("INSERT INTO legacy_payment_refunds VALUES('reserved',?,?,'ticket',NULL,'TICKET','RESERVED','CNY','2','2','0','0','0','2','0.00000000','0.00000000','0.00000000','0.00000000','2','0','0','0.00000000','0.00000000','0.00000000',NULL,NULL,1,1,NULL)")
        .bind(&order).bind(&user).execute(&mut *tx).await.unwrap();
    store.import_refund_recovery_record(&mut tx,&json!({"id":"reserved","order_id":order,"user_id":user,"reason":"fixture","provider_request_id":"fixture"})).await.unwrap();
    tx.commit().await.unwrap();
    let path = "admin/tickets/ticket/status";
    let change = json!({"status":"CLOSED","message":"review complete"});
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(change.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (code, body) = api(
        &app,
        "POST",
        path,
        Some(change),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(code, 200, "{} {}", body["reason"], body["message"]);
    assert_eq!(body["data"]["ticket"]["status"], "CLOSED");
    assert_eq!(body["data"]["refund"]["status"], "FAILED");
    assert_eq!(body["data"]["refund"]["error_code"], "MISSING_TRADE_NO");
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn linked_refund_details_follow_current_id_and_hide_recovery_inputs() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO support_tickets(id,document,updated_us) VALUES('ticket','{"id":"ticket","user_id":"b","order_id":"order","refund_id":"later","category":"REFUND","status":"RESOLVED"}',1);
        INSERT INTO ticket_refund_details VALUES('ticket','{"id":"later","order_id":"order","status":"PENDING","reason":"old"}');
        INSERT INTO legacy_payment_refunds VALUES('later','order','b','ticket',NULL,'TICKET','SUCCEEDED','CNY','1.50','1.50','0.02','3.00','0.04','1.48','0.12345678','0','0','0','1.50','0.02','0.04','0.12345678','0','0',NULL,2,1,2,NULL);"#).execute(&mut *tx).await.unwrap();
    let private = json!({"id":"later","order_id":"order","user_id":"b","reason":"later reason","provider_refund_id":"receipt","provider_request_id":"synthetic-request","idempotency_key":"synthetic-key"});
    store
        .import_refund_recovery_record(&mut tx, &private)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (viewer, path) in [("a", "admin/tickets/ticket"), ("b", "tickets/ticket")] {
        let session = login(&app, viewer).await;
        let (code, body) = api(&app, "GET", path, None, session["access_token"].as_str()).await;
        assert_eq!(code, 200);
        let refund = &body["data"]["refund"];
        assert_eq!(refund["id"], "later");
        assert_eq!(refund["status"], "SUCCEEDED");
        assert_eq!(refund["reason"], "later reason");
        assert_eq!(refund["provider_refund_id"], "receipt");
        assert_eq!(refund["base_points"].to_string(), "0.12345678");
        assert!(refund["settled_at"].is_string());
        for field in [
            "provider_request_id",
            "idempotency_key",
            "user_id",
            "submitted_at",
            "error_code",
        ] {
            assert!(refund.get(field).is_none());
        }
    }
    // Before encrypted recovery inputs were imported, only the historical detail
    // carried the public reason. The accounting row still owns status and amounts.
    sqlx::query("DELETE FROM refund_recovery_records WHERE refund_id='later'")
        .execute(&db)
        .await
        .unwrap();
    let member = login(&app, "b").await;
    let jwt = member["access_token"].as_str();
    let (code, body) = api(&app, "GET", "tickets/ticket", None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["refund"]["reason"], "old");
    assert_eq!(body["data"]["refund"]["status"], "SUCCEEDED");
    sqlx::query("UPDATE support_tickets SET document=json_set(document,'$.order_id','other') WHERE id='ticket'").execute(&db).await.unwrap();
    let (code, body) = api(&app, "GET", "tickets/ticket", None, jwt).await;
    assert_ne!(code, 200);
    assert!(body.get("data").is_none_or(Value::is_null));
}

#[tokio::test]
async fn admin_ticket_status_updates_the_member_timeline() {
    let (_dir, app, db) = fixture().await;
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        UPDATE panel_settings SET support_tickets_enabled=1,support_tickets_user_visible=1;",
    )
    .execute(&db)
    .await
    .unwrap();
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let ops = admin["access_token"].as_str();
    let jwt = member["access_token"].as_str();
    let (_, created) = api(
        &app,
        "POST",
        "tickets",
        Some(json!({"category":"ACCOUNT","title":"fixture","message":"help"})),
        jwt,
    )
    .await;
    let id = created["data"]["ticket"]["id"].as_str().unwrap();
    let path = format!("admin/tickets/{id}/status");
    let change = json!({"status":" resolved ","message":"  complete  "});
    assert_eq!(
        api(&app, "POST", &path, Some(change.clone()), jwt).await.0,
        403
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &path,
            Some(json!({"status":"CANCELLED"})),
            ops
        )
        .await
        .0,
        400
    );
    let (code, resolved) = api(&app, "POST", &path, Some(change), ops).await;
    assert_eq!(code, 200);
    assert_eq!(resolved["data"]["ticket"]["status"], "RESOLVED");
    assert!(resolved["data"]["ticket"]["resolved_at"].is_string());
    let messages = &resolved["data"]["messages"];
    assert_eq!(messages[1]["body"], "complete");
    assert_eq!(messages[1]["author_id"], "a");
    assert_eq!(messages[2]["event_type"], "STATUS_CHANGED");
    assert_eq!(messages[2]["event_data"], r#"{"status":"RESOLVED"}"#);
    assert_eq!(
        api(&app, "GET", "tickets/summary", None, jwt).await.1["data"]["unread"],
        1
    );
    let (code, closed) = api(&app, "POST", &path, Some(json!({"status":"CLOSED"})), ops).await;
    assert_eq!(code, 200);
    assert!(closed["data"]["ticket"]["closed_at"].is_string());
    assert_eq!(closed["data"]["messages"].as_array().unwrap().len(), 4);
    assert_eq!(
        api(
            &app,
            "POST",
            &path,
            Some(json!({"status":"IN_PROGRESS"})),
            ops
        )
        .await
        .0,
        409
    );
    let doc = json!({"id":"refund","user_id":"b","category":"REFUND","order_id":"order","status":"IN_PROGRESS"});
    sqlx::query("INSERT INTO support_tickets(id,document,updated_us) VALUES('refund',?,1)")
        .bind(doc.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO payment_history_records VALUES('order','order','b',1,NULL,'REFUND_PENDING','balance','','','','',zeroblob(32))").execute(&db).await.unwrap();
    let close = json!({"status":"CLOSED"});
    let path = "admin/tickets/refund/status";
    let (code, response) = api(&app, "POST", path, Some(close.clone()), ops).await;
    assert_eq!(code, 409);
    assert_eq!(response["reason"], "REFUND_RECORD_MISSING");
    sqlx::query("UPDATE payment_history_records SET status='COMPLETED' WHERE id='order'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", path, Some(close), ops).await.0, 200);
}

#[tokio::test]
async fn account_ticket_creation_snapshots_owned_key_and_initial_read() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let jwt = member["access_token"].as_str();
    let ops = admin["access_token"].as_str();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO personal_keys(id,user_id,group_id,name,lookup,envelope,policy,created_at,updated_at)
        SELECT id,id,'00000000-0000-7000-8000-000000000001','Synthetic key',randomblob(32),zeroblob(64),'{}','then','then' FROM users;").execute(&db).await.unwrap();
    let mut input =
        json!({"category":" account ","title":"  Help  ","message":" question ","api_key_id":"b"});
    // The legacy switches are all off in this installation. Ownership is still required.
    assert_eq!(
        api(&app, "POST", "tickets", Some(input.clone()), None)
            .await
            .0,
        401
    );
    sqlx::query("UPDATE panel_settings SET support_tickets_enabled=0,support_tickets_user_visible=0,support_ticket_account_enabled=0").execute(&db).await.unwrap();
    input["api_key_id"] = "a".into();
    assert_eq!(
        api(&app, "POST", "tickets", Some(input.clone()), jwt)
            .await
            .0,
        404
    );
    input["api_key_id"] = "b".into();
    input["title"] = "测".repeat(121).into();
    assert_eq!(
        api(&app, "POST", "tickets", Some(input.clone()), jwt)
            .await
            .0,
        400
    );
    input["title"] = " Help ".into();
    let (code, result) = api(&app, "POST", "tickets", Some(input), jwt).await;
    assert_eq!(code, 200);
    let ticket = &result["data"]["ticket"];
    assert_eq!(ticket["title"], "Help");
    assert_eq!(ticket["api_key_name_snapshot"], "Synthetic key");
    assert_eq!(ticket["group_name_snapshot"], "default");
    assert_eq!(result["data"]["messages"][0]["body"], "question");
    let id = ticket["id"].as_str().unwrap();
    let read: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM support_ticket_reads WHERE ticket_id=? AND reader_id='b'",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(read, 1);
    assert_eq!(
        api(&app, "GET", "tickets/summary", None, jwt).await.1["data"]["unread"],
        0
    );
    let summary = api(&app, "GET", "admin/tickets/summary", None, ops).await.1;
    assert_eq!(summary["data"]["unread"], 1);
    assert_eq!(summary["data"]["total"], 1);
    sqlx::query("UPDATE personal_keys SET name='New name' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &format!("tickets/{id}"), None, jwt)
            .await
            .1["data"]["ticket"]["api_key_name_snapshot"],
        "Synthetic key"
    );
    let (code, result) = api(
        &app,
        "POST",
        "tickets",
        Some(json!({"category":"ACCOUNT","title":"Help","message":"question"})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert!(result["data"]["ticket"].get("api_key_id").is_none());
}

#[tokio::test]
async fn ticket_reads_are_private_and_legacy_switches_do_not_hide_history() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    for (id, owner) in [("one", "b"), ("two", "a")] {
        let doc = json!({"id":id,"user_id":owner,"category":"ACCOUNT","title":"Synthetic help","status":"PENDING_ADMIN","origin":"USER","refund_decision":"NONE","created_at":"2025-01-01T00:00:00Z","updated_at":"2025-01-01T00:00:00Z"});
        sqlx::query("INSERT INTO support_tickets(id,document,updated_us,user_activity_us,admin_activity_us) VALUES(?,?,1,1,2)").bind(id).bind(doc.to_string()).execute(&db).await.unwrap();
    }
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = member["access_token"].as_str();
    let ops = admin["access_token"].as_str();
    assert_eq!(
        api(&app, "GET", "admin/tickets/summary", None, jwt).await.0,
        403
    );
    let (_, s) = api(&app, "GET", "tickets/summary", None, jwt).await;
    assert_eq!(
        s["data"],
        json!({"total":1,"unread":1,"feature_enabled":true,"can_create_account":true,"can_create_refund":false})
    );
    assert_eq!(
        api(&app, "POST", "tickets/two/read", None, jwt).await.0,
        404
    );
    for _ in 0..2 {
        assert_eq!(
            api(&app, "POST", "tickets/one/read", None, jwt).await.0,
            200
        );
    }
    assert_eq!(
        api(&app, "GET", "tickets?unread=true", None, jwt).await.1["data"]["total"],
        0
    );
    assert_eq!(
        api(&app, "GET", "admin/tickets/summary", None, ops).await.1["data"]["unread"],
        2
    );
    assert_eq!(
        api(&app, "POST", "admin/tickets/one/read", None, ops)
            .await
            .0,
        200
    );
    let (_, list) = api(
        &app,
        "GET",
        "admin/tickets?category=account&search=Synthetic",
        None,
        ops,
    )
    .await;
    assert_eq!(list["data"]["total"], 2);
    assert_eq!(
        api(&app, "GET", "admin/tickets/summary", None, ops).await.1["data"]["unread"],
        1
    );
    assert_eq!(api(&app, "GET", "tickets/two", None, jwt).await.0, 404);
    let (code, reply) = api(
        &app,
        "POST",
        "tickets/one/messages",
        Some(json!({"message":"  question  "})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(reply["data"]["messages"][0]["body"], "question");
    assert!(reply["data"].get("user").is_none());
    let (code, reply) = api(
        &app,
        "POST",
        "admin/tickets/one/messages",
        Some(json!({"message":"answer"})),
        ops,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(reply["data"]["ticket"]["status"], "PENDING_USER");
    assert_eq!(reply["data"]["messages"][1]["author_role"], "ADMIN");
    assert_eq!(reply["data"]["user"]["id"], "b");
    let detail = api(&app, "GET", "tickets/one", None, jwt).await.1;
    assert_eq!(detail["data"]["permissions"]["can_close"], true);
    assert_eq!(detail["data"]["messages"].as_array().unwrap().len(), 2);
    assert_eq!(
        api(&app, "POST", "tickets/two/cancel", None, jwt).await.0,
        404
    );
    assert_eq!(
        api(&app, "POST", "tickets/one/cancel", None, jwt).await.0,
        409
    );
    let (code, closed) = api(&app, "POST", "tickets/one/close", None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(closed["data"]["ticket"]["status"], "CLOSED");
    assert_eq!(closed["data"]["messages"][2]["event_type"], "TICKET_CLOSED");
    assert_eq!(
        api(&app, "POST", "tickets/one/reopen", None, jwt).await.0,
        409
    );
    assert_eq!(
        api(&app, "POST", "tickets/two/cancel", None, ops).await.1["data"]["ticket"]["status"],
        "CANCELLED"
    );
    assert_eq!(
        api(
            &app,
            "POST",
            "tickets/one/messages",
            Some(json!({"message":"late"})),
            jwt
        )
        .await
        .0,
        409
    );
    sqlx::query("UPDATE support_tickets SET document=json_set(document,'$.status','RESOLVED','$.resolved_at','2001-01-01T00:00:00Z') WHERE id='one'").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", "tickets/one/reopen", None, jwt).await.0,
        409
    );
    sqlx::query("UPDATE support_tickets SET document=json_set(document,'$.resolved_at',strftime('%Y-%m-%dT%H:%M:%fZ','now')) WHERE id='one'").execute(&db).await.unwrap();
    let (code, reopened) = api(&app, "POST", "tickets/one/reopen", None, jwt).await;
    assert_eq!(code, 200);
    let ticket = &reopened["data"]["ticket"];
    assert_eq!(ticket["status"], "PENDING_ADMIN");
    assert_eq!(ticket["reopen_count"], 1);
    assert!(ticket.get("resolved_at").is_none());
    sqlx::query("UPDATE support_tickets SET document=json_set(document,'$.status','RESOLVED','$.resolved_at',strftime('%Y-%m-%dT%H:%M:%fZ','now')) WHERE id='one'").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", "tickets/one/reopen", None, jwt).await.0,
        409
    );
}
