use super::*;

#[tokio::test]
async fn imported_plan_rejects_understock_and_pending_deletion() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    let item = format!("admin/payment/plans/{id}");
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('group','Opening','openai','subscription');
        INSERT INTO legacy_payment_order_manifest VALUES(1,'source',1,0,0,0);
        INSERT INTO legacy_stock_manifest VALUES(1,'source',1,1,1,0,0);
        INSERT INTO payment_history_records VALUES('order','o','owner',0,NULL,'PENDING','subscription','','','','',X'1234');").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_plan_stock VALUES(?,3,1)")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO payment_plan_details(id,group_id,name,price,created_us,updated_us) VALUES(?,'group','Opening','1.00',1,2)").bind(&id).execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO legacy_order_inventory(id,plan_id,inventory_status) VALUES('o',?,'RESERVED')",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    let (s, r) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"stock_quantity":0,"name":"Failed"})),
        jwt,
    )
    .await;
    assert_eq!(
        (s, r["reason"].as_str()),
        (409, Some("PLAN_STOCK_BELOW_FROZEN"))
    );
    let (s, r) = api(&app, "DELETE", &item, None, jwt).await;
    assert_eq!((s, r["reason"].as_str()), (409, Some("PENDING_ORDERS")));
    sqlx::query("INSERT INTO order_cancellations(id,order_id,source_id,actor_id,actor_kind,released_plan_id,created_us,created_at) SELECT 'c','o','source',id,'admin',?,1,'1970-01-01T00:00:00Z' FROM users WHERE role='admin' LIMIT 1").bind(&id).execute(&db).await.unwrap();
    let (s, r) = api(&app, "PUT", &item, Some(json!({"stock_quantity":0})), jwt).await;
    assert_eq!(s, 200, "{}", r["reason"]);
    assert_eq!(r["data"]["stock_frozen"], 0);
    assert_eq!(r["data"]["name"], "Opening");
    assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    let opening: (i64, i64) =
        sqlx::query_as("SELECT stock_quantity,stock_frozen FROM legacy_plan_stock WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(opening, (3, 1));
}

#[tokio::test]
async fn plan_editor_creates_patches_and_deletes_with_live_stock() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let auth = a["access_token"].as_str();
    let path = "admin/payment/plans";
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let form = json!({"group_id":uuid::Uuid::now_v7().to_string(),"name":"Student","price":12.345,"original_price":20,"currency":" cny ","validity_days":30,"validity_unit":"days","stock_enabled":true,"stock_quantity":4});
    let (s, r) = api(&app, "POST", path, Some(form), auth).await;
    assert_eq!(s, 201);
    let p = &r["data"];
    assert_eq!(p["price_points"], 12.35);
    assert_eq!(p["currency"], "CNY");
    assert_eq!(p["stock_available"], 4);
    assert_eq!(p["reset_card_validity_days"], 30);
    let item = format!("{path}/{}", p["id"].as_str().unwrap());
    let (s, r) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"for_sale":true,"original_price":null,"stock_enabled":false})),
        auth,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(r["data"]["for_sale"], true);
    assert_eq!(r["data"]["original_price"].as_f64(), Some(20.0));
    assert!(r["data"]["stock_quantity"].is_null());
    let (s, r) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"stock_enabled":true})),
        auth,
    )
    .await;
    assert_eq!(
        (s, r["reason"].as_str()),
        (400, Some("PLAN_STOCK_REQUIRED"))
    );
    assert_eq!(api(&app, "DELETE", &item, None, auth).await.0, 200);
    assert_eq!(
        api(&app, "GET", path, None, auth).await.1["data"],
        json!([])
    );
    assert_eq!(api(&app, "PUT", &item, Some(json!({})), auth).await.0, 404);
}

#[tokio::test]
async fn plan_catalog_lists_unsold_plans_and_preserves_exact_prices_and_stock() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let path = "admin/payment/plans";
    assert_eq!(api(&app, "GET", path, None, jwt).await.0, 503);
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO groups(id,name,platform,config) VALUES('pg','Composite','composite','{\"daily_limit_usd\":12.5}');
        INSERT INTO legacy_plan_stock VALUES('limited',7,3),('unlimited',NULL,0);
        INSERT INTO payment_plan_details(id,group_id,name,price,original_price,currency,for_sale,sort_order,created_us,updated_us) VALUES
            ('limited','pg','Limited','123456789012345678.12','0.00','CNY',0,1,1,2),
            ('unlimited','missing','Open','1.00',NULL,'',1,2,3,4);").execute(&db).await.unwrap();
    let (status, data) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(status, 200);
    let rows = data["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["stock_available"], 4);
    assert_eq!(rows[0]["for_sale"], false);
    assert_eq!(rows[0]["price"].to_string(), "123456789012345678.12");
    assert_eq!(rows[0]["price_points"], rows[0]["price"]);
    assert_eq!(rows[0]["daily_limit_points"], 12.5);
    assert_eq!(rows[0]["group_platform"], "composite");
    assert_eq!(rows[1]["stock_enabled"], false);
    assert_eq!(rows[1].get("stock_available"), Some(&Value::Null));
    assert!(rows[1].get("original_price").is_none() && rows[1].get("currency").is_none());
    for (permission, expected) in [("payment.plans.read", 200), ("payment.plans.write", 403)] {
        let (s,key)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"plan catalog","enabled":true,"policy":{"global_permissions":[permission]}})),jwt).await;
        assert_eq!(s, 200);
        let req = Request::get(format!("/api/v1/{path}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            expected
        );
    }
}

#[tokio::test]
async fn order_archive_uses_original_admin_and_id_contracts() {
    let (_tmp, app, db) = fixture().await;
    let url = format!("admin/payment/orders/{}", uuid::Uuid::now_v7());
    assert_eq!(api(&app, "DELETE", &url, None, None).await.0, 401);
    let b = login(&app, "b").await;
    assert_eq!(
        api(&app, "DELETE", &url, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let a = login_only(&app, "a").await;
    let jwt = a["access_token"].as_str();
    assert_eq!(api(&app, "DELETE", &url, None, jwt).await.0, 423);
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    assert_eq!(
        api(&app, "DELETE", "admin/payment/orders/bad", None, jwt)
            .await
            .0,
        400
    );
    assert_eq!(api(&app, "DELETE", &url, None, jwt).await.0, 503);
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "DELETE", &url, None, jwt).await.1["reason"],
        "NOT_FOUND"
    );
}

#[tokio::test]
async fn orders_read_requires_admin_and_a_certified_source() {
    let (_tmp, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let normal = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let list = "admin/payment/orders";
    let id = format!("{list}/{}", uuid::Uuid::now_v7());
    for path in [list, &id] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
        assert_eq!(
            api(&app, "GET", path, None, normal["access_token"].as_str())
                .await
                .0,
            403
        );
        assert_eq!(api(&app, "GET", path, None, jwt).await.0, 503);
    }
    assert_eq!(
        api(&app, "GET", &format!("{list}/bad"), None, jwt).await.0,
        400
    );
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", list, None, jwt).await.1["data"],
        json!({"page":1,"page_size":20,"total":0,"pages":1,"items":[]})
    );
    assert_eq!(
        api(&app, "GET", &id, None, jwt).await.1["reason"],
        "NOT_FOUND"
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", list, None, jwt).await.1["reason"],
        "PAYMENT_ORDER_HISTORY_UNAVAILABLE"
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn authenticated_payment_fields_and_indexes_reject_tampering() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let user = uuid::Uuid::now_v7().to_string();
    let audit = uuid::Uuid::now_v7().to_string();
    let order =
        json!({"id":id,"user_id":user,"out_trade_no":"AB.[%_]","qr_code":"sensitive-test-qr"});
    let event = json!({"id":audit,"order_id":id,"detail":"sensitive-test-audit"});
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &order, 1, None)
        .await
        .unwrap();
    store
        .import_payment_history_record(&mut tx, "audit", &event, 3, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let list = "admin/payment/orders";
    let url = format!("{list}/{id}");
    assert_eq!(
        api(&app, "GET", &url, None, jwt).await.1["data"],
        json!({"order":order,"auditLogs":[event]})
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{list}?keyword=ab.%5B%25_%5D"),
            None,
            jwt
        )
        .await
        .1["data"]["total"],
        1
    );
    sqlx::query(
        "UPDATE payment_history_records SET envelope=zeroblob(length(envelope)) WHERE kind='audit'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "GET", &url, None, jwt).await.0, 503);
    sqlx::query("UPDATE payment_history_records SET name='changed' WHERE kind='order'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", list, None, jwt).await.0, 503);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn archive_requires_matching_evidence_rolls_back_and_serializes_two_sessions() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_hold_manifest VALUES(1,'src',1,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'src',8,0,0,0);",
    )
    .execute(&db)
    .await
    .unwrap();
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'order@example.test','unused','user')").bind(&owner).execute(&db).await.unwrap();
    let hold = uuid::Uuid::now_v7().to_string();
    let policy = |source: &str, inventory: &str, hold: Value| json!({"source":source,"inventory_status":inventory,"wallet_hold_id":hold});
    let mut ids = vec![];
    let mut tx = db.begin().await.unwrap();
    for (status, evidence) in [
        ("CANCELLED", None),
        ("CANCELLED", Some(policy("elsewhere", "NONE", Value::Null))),
        ("CANCELLED", Some(policy("src", "RESERVED", Value::Null))),
        ("COMPLETED", Some(policy("src", "NONE", Value::Null))),
        ("CANCELLED", Some(policy("src", "NONE", json!(hold)))),
        ("CANCELLED", Some(policy("src", "NONE", Value::Null))),
        (
            "CANCELLED",
            Some(json!({"source":"src","inventory_status":"NONE"})),
        ),
        (
            "CANCELLED",
            Some(policy(
                "src",
                "NONE",
                json!(uuid::Uuid::now_v7().to_string()),
            )),
        ),
    ] {
        let id = uuid::Uuid::now_v7().to_string();
        let mut dto = json!({"id":id,"user_id":owner,"status":status,"out_trade_no":id});
        if let Some(p) = evidence {
            dto["__archive_v1"] = p;
        }
        store
            .import_payment_history_record(&mut tx, "order", &dto, 1, None)
            .await
            .unwrap();
        ids.push(id);
    }
    sqlx::query("INSERT INTO legacy_wallet_holds VALUES(?,?,'subscription','fixture','held','1','0','1','0','0','0',1,1)").bind(&hold).bind(&owner).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let a = login(&app, "a").await;
    let second = login_only(&app, "a").await;
    let (jwt, other) = (a["access_token"].as_str(), second["access_token"].as_str());
    let list = "admin/payment/orders";
    let url = |i: usize| format!("{list}/{}", ids[i]);
    for (i, code, reason) in [
        (0, 503, "PAYMENT_ORDER_ARCHIVE_UNAVAILABLE"),
        (1, 503, "PAYMENT_ORDER_ARCHIVE_UNAVAILABLE"),
        (2, 409, "ORDER_CANCELLATION_INCOMPLETE"),
        (3, 400, "INVALID_STATUS"),
        (4, 409, "ORDER_CANCELLATION_INCOMPLETE"),
        (6, 503, "PAYMENT_ORDER_ARCHIVE_UNAVAILABLE"),
        (7, 409, "ORDER_CANCELLATION_INCOMPLETE"),
    ] {
        let res = api(&app, "DELETE", &url(i), None, jwt).await;
        assert_eq!((res.0, res.1["reason"].as_str()), (code, Some(reason)));
        let doc = api(&app, "GET", &url(i), None, jwt).await.1;
        assert_eq!(doc["data"]["order"]["id"], ids[i]);
        assert!(!doc.to_string().contains("__archive_v1"));
    }
    sqlx::query("UPDATE legacy_wallet_holds SET user_id='b',status='released'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "DELETE", &url(4), None, jwt).await.0, 409);
    sqlx::query("UPDATE legacy_wallet_holds SET user_id=?")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TRIGGER refuse_event BEFORE INSERT ON payment_order_archives BEGIN SELECT RAISE(ABORT,'injected'); END;").execute(&db).await.unwrap();
    assert_ne!(api(&app, "DELETE", &url(4), None, jwt).await.0, 200);
    assert_eq!(api(&app, "GET", &url(4), None, jwt).await.0, 200);
    sqlx::query("DROP TRIGGER refuse_event")
        .execute(&db)
        .await
        .unwrap();
    let path = url(4);
    let (one, two) = tokio::join!(
        api(&app, "DELETE", &path, None, jwt),
        api(&app, "DELETE", &path, None, other)
    );
    assert!(matches!(
        (one.0, two.0),
        (200, 404 | 409) | (404 | 409, 200)
    ));
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 404);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{list}?keyword={}", ids[4]),
            None,
            jwt
        )
        .await
        .1["data"]["total"],
        0
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{list}?page=2&page_size=5"),
            None,
            jwt
        )
        .await
        .1["data"]["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let events:(i64,i64,String,String)=sqlx::query_as("SELECT (SELECT count(*) FROM payment_order_archives),(SELECT count(*) FROM payment_history_records),action,actor_id FROM payment_order_archives").fetch_one(&db).await.unwrap();
    assert_eq!(events, (1, 8, "ORDER_ARCHIVED".into(), "a".into()));
    sqlx::query("UPDATE payment_history_records SET status='PAID' WHERE id=?")
        .bind(&ids[5])
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "DELETE", &url(5), None, jwt).await.0, 503);
}

#[cfg(feature = "legacy-postgres")]
async fn certify_order_source(db: &sqlx::SqlitePool, orders: i64) {
    sqlx::raw_sql(&format!(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
         INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
         INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0);
         INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
         INSERT INTO legacy_wallet_history_manifest VALUES(1,'src',0,'0.00000000');
         INSERT INTO legacy_point_manifest VALUES(1,'src',0,0,'0.00000000','0.00000000');
         INSERT INTO legacy_payment_order_manifest VALUES(1,'src',{orders},0,0,0);
         INSERT INTO legacy_stock_manifest VALUES(1,'src',0,{orders},0,0,0);
         INSERT INTO legacy_payment_config VALUES(1,'src','{{\"payment_enabled\":\"true\"}}','',0,1);
         INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);"
    ))
    .execute(db)
    .await
    .unwrap();
}

#[cfg(feature = "legacy-postgres")]
async fn import_order(
    dir: &std::path::Path,
    db: &sqlx::SqlitePool,
    id: &str,
    owner: &str,
    document: Value,
) {
    let store = easyapi::Store::open(&dir.join("app.sqlite")).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    store
        .import_payment_history_record(&mut tx, "order", &document, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(document["id"], id);
    assert_eq!(document["user_id"], owner);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn pending_offline_order_cancel_releases_only_its_reserved_inventory() {
    let (dir, app, db) = fixture().await;
    certify_order_source(&db, 1).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&owner)
        .bind(format!("{owner}@example.test"))
        .execute(&db)
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    let plan = uuid::Uuid::now_v7().to_string();
    let document = json!({
        "id": order,
        "user_id": owner,
        "status": "PENDING",
        "order_type": "subscription",
        "payment_type": "",
        "payment_trade_no": "",
        "out_trade_no": order,
        "plan_id": plan,
        "__archive_v1": {
            "source": "src",
            "inventory_status": "RESERVED",
            "wallet_hold_id": null
        }
    });
    import_order(dir.path(), &db, &order, &owner, document).await;
    sqlx::raw_sql(&format!(
        "INSERT INTO legacy_plan_stock VALUES('{plan}',4,1);
         INSERT INTO legacy_order_inventory VALUES('{order}','order','{plan}','RESERVED',10,NULL,NULL);
         UPDATE legacy_stock_manifest SET plans=1,orders=1,reserved=1;"
    ))
    .execute(&db)
    .await
    .unwrap();

    let user = login(&app, &owner).await;
    let admin = login(&app, "a").await;
    let user_token = user["access_token"].as_str();
    let admin_token = admin["access_token"].as_str();
    let admin_path = format!("admin/payment/orders/{order}/cancel");
    let user_path = format!("payment/orders/{order}/cancel");

    assert_eq!(
        api(&app, "POST", &admin_path, None, user_token).await.0,
        403
    );
    let cancelled = api(&app, "POST", &user_path, None, user_token).await;
    assert_eq!(cancelled.0, 200);
    assert_eq!(cancelled.1["data"], json!({"message":"cancelled"}));
    assert_eq!(
        sqlx::query_as::<_, (String, i64)>(
            "SELECT inventory_status,(SELECT stock_frozen FROM current_plan_stock WHERE id=?) FROM current_order_inventory WHERE id=?",
        )
        .bind(&plan)
        .bind(&order)
        .fetch_one(&db)
        .await
        .unwrap(),
        ("RELEASED".into(), 0)
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_cancellations WHERE order_id=?")
            .bind(&order)
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    let detail = api(
        &app,
        "GET",
        &format!("admin/payment/orders/{order}"),
        None,
        admin_token,
    )
    .await;
    assert_eq!(detail.0, 200);
    assert_eq!(detail.1["data"]["order"]["status"], "CANCELLED");
    assert_eq!(
        detail.1["data"]["auditLogs"][0]["action"],
        "ORDER_CANCELLED"
    );
    assert!(!detail.1.to_string().contains("__archive_v1"));
    assert_eq!(
        api(&app, "POST", &user_path, None, user_token).await.1["reason"],
        "INVALID_STATUS"
    );
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/payment/orders?status=CANCELLED",
            None,
            admin_token,
        )
        .await
        .1["data"]["total"],
        1
    );
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/payment/orders/{order}"),
            None,
            admin_token,
        )
        .await
        .0,
        200
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn purging_former_admin_keeps_other_owners_order_events() {
    let former = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let (dir, app, db) = fixture_with_ids("a", &owner).await;
    certify_order_source(&db, 1).await;
    sqlx::query("INSERT INTO legacy_email_identity_manifest(singleton,source_id,source_rows) VALUES(1,'src',0)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'admin' FROM users WHERE id='a'")
        .bind(&former).bind(format!("{former}@example.test")).execute(&db).await.unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    let plan = uuid::Uuid::now_v7().to_string();
    import_order(
        dir.path(),
        &db,
        &order,
        &owner,
        json!({
            "id":order,"user_id":owner,"status":"PENDING","order_type":"subscription",
            "payment_type":"","payment_trade_no":"","out_trade_no":order,"plan_id":plan,
            "__archive_v1":{"source":"src","inventory_status":"RESERVED","wallet_hold_id":null}
        }),
    )
    .await;
    sqlx::query("INSERT INTO legacy_plan_stock VALUES(?,4,1)")
        .bind(&plan)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_order_inventory VALUES(?,'order',?,'RESERVED',10,NULL,NULL)")
        .bind(&order)
        .bind(&plan)
        .execute(&db)
        .await
        .unwrap();
    let operator = login(&app, &former).await;
    let token = operator["access_token"].as_str();
    let path = format!("admin/payment/orders/{order}");
    assert_eq!(
        api(&app, "POST", &format!("{path}/cancel"), None, token)
            .await
            .0,
        200
    );
    assert_eq!(
        api(&app, "GET", &path, None, token).await.1["data"]["auditLogs"][0]["operator"],
        "admin"
    );
    assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 200);
    let admin = login(&app, "a").await;
    let admin_token = admin["access_token"].as_str();
    let account = format!("admin/users/{former}");
    assert_eq!(
        api(
            &app,
            "PUT",
            &account,
            Some(json!({"role":"user"})),
            admin_token
        )
        .await
        .0,
        200
    );
    assert_eq!(
        api(&app, "DELETE", &account, None, admin_token).await.0,
        200
    );
    drop(app);
    let app = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let member = login(&app, &owner).await;
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("payment/orders/{order}"),
            None,
            member["access_token"].as_str()
        )
        .await
        .0,
        404
    );
    let events: (String, String, i64) = sqlx::query_as(
        "SELECT a.actor_id,c.actor_id,p.stock_frozen
        FROM payment_order_archives a JOIN order_cancellations c USING(order_id)
        JOIN current_plan_stock p ON p.id=c.released_plan_id WHERE a.order_id=?",
    )
    .bind(order)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(events, (former.clone(), former, 0));
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn wallet_release_failure_rolls_back_order_cancellation_and_can_retry() {
    let (dir, app, db) = fixture().await;
    certify_order_source(&db, 1).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&owner)
        .bind(format!("{owner}@example.test"))
        .execute(&db)
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    let hold = uuid::Uuid::now_v7().to_string();
    let grant = uuid::Uuid::now_v7().to_string();
    let document = json!({
        "id": order,
        "user_id": owner,
        "status": "PENDING",
        "order_type": "subscription",
        "payment_type": "",
        "payment_trade_no": "",
        "out_trade_no": order,
        "plan_id": null,
        "wallet_amount": 0.00000003,
        "__archive_v1": {
            "source": "src",
            "inventory_status": "NONE",
            "wallet_hold_id": hold
        }
    });
    import_order(dir.path(), &db, &order, &owner, document).await;
    sqlx::query("UPDATE wallet_balances SET recharge_balance='9.99999999',bonus_balance='0.00000001',frozen_recharge_balance='0.00000001',frozen_bonus_balance='0.00000002',total_recharged='10.00000000' WHERE user_id=?")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(&format!(
        "INSERT INTO legacy_order_inventory VALUES('{order}','order',NULL,'NONE',NULL,NULL,NULL);
         UPDATE legacy_stock_manifest SET orders=1;
         INSERT INTO wallet_bonus_grants VALUES('{grant}','{owner}','0.00000004','0.00000002','0.00000002','0.00000000','0.00000000','0.00000000','fixture','{grant}','held',1,1,NULL);
         INSERT INTO legacy_grant_openings VALUES('{owner}',1,'0.00000002','0.00000002','0.00000002','0.00000002',1);
         INSERT INTO legacy_wallet_holds VALUES('{hold}','{owner}','subscription_order','{order}','held','0.00000003','0.00000002','0.00000001','0.00000000','0.00000000','0.00000000',1,1);
         INSERT INTO legacy_hold_allocations VALUES('{hold}-allocation','{hold}','{grant}','0.00000002','0.00000000',1);
         INSERT INTO legacy_hold_openings VALUES('{owner}','0.00000002','0.00000001','0.00000002','0.00000001',1);"
    ))
    .execute(&db)
    .await
    .unwrap();

    let user = login(&app, &owner).await;
    let token = user["access_token"].as_str();
    let path = format!("payment/orders/{order}/cancel");
    sqlx::raw_sql(
        "CREATE TRIGGER refuse_order_release BEFORE INSERT ON order_wallet_releases BEGIN SELECT RAISE(ABORT,'injected'); END;",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_ne!(api(&app, "POST", &path, None, token).await.0, 200);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_cancellations")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id=?",
        )
        .bind(&owner)
        .fetch_one(&db)
        .await
        .unwrap(),
        (
            "9.99999999".into(),
            "0.00000001".into(),
            "0.00000001".into(),
            "0.00000002".into()
        )
    );
    sqlx::query("DROP TRIGGER refuse_order_release")
        .execute(&db)
        .await
        .unwrap();
    let cancelled = api(&app, "POST", &path, None, token).await;
    assert_eq!(cancelled.0, 200);
    assert_eq!(cancelled.1["data"], json!({"message":"cancelled"}));
    assert_eq!(
        sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id=?",
        )
        .bind(&owner)
        .fetch_one(&db)
        .await
        .unwrap(),
        (
            "10.00000000".into(),
            "0.00000003".into(),
            "0.00000000".into(),
            "0.00000000".into()
        )
    );
    assert_eq!(
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT remaining_amount,frozen_amount,status FROM wallet_bonus_grants WHERE id=?",
        )
        .bind(&grant)
        .fetch_one(&db)
        .await
        .unwrap(),
        ("0.00000004".into(), "0.00000000".into(), "active".into())
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM current_order_wallet_holds WHERE id=?",
        )
        .bind(&hold)
        .fetch_one(&db)
        .await
        .unwrap(),
        "released"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_wallet_releases WHERE order_id=?")
            .bind(&order)
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn pending_order_without_payment_type_is_not_treated_as_offline() {
    let (dir, app, db) = fixture().await;
    certify_order_source(&db, 1).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&owner)
        .bind(format!("{owner}@example.test"))
        .execute(&db)
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    import_order(
        dir.path(),
        &db,
        &order,
        &owner,
        json!({
            "id": order,
            "user_id": owner,
            "status": "PENDING",
            "order_type": "subscription",
            "payment_trade_no": "",
            "out_trade_no": order,
            "plan_id": null,
            "__archive_v1": {"source":"src","inventory_status":"NONE","wallet_hold_id":null}
        }),
    )
    .await;
    sqlx::query("INSERT INTO legacy_order_inventory(id,kind,plan_id,inventory_status,reserved_us,consumed_us,released_us) VALUES(?,'order',NULL,'NONE',NULL,NULL,NULL)")
        .bind(&order)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE legacy_stock_manifest SET orders=1")
        .execute(&db)
        .await
        .unwrap();

    let user = login(&app, &owner).await;
    let (status, body) = api(
        &app,
        "POST",
        &format!("payment/orders/{order}/cancel"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(
        (status, body["reason"].as_str()),
        (503, Some("PAYMENT_PROVIDER_QUERY_UNAVAILABLE"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_cancellations")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn nonzero_wallet_order_without_hold_is_not_cancelled() {
    let (dir, app, db) = fixture().await;
    certify_order_source(&db, 1).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&owner)
        .bind(format!("{owner}@example.test"))
        .execute(&db)
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    import_order(
        dir.path(),
        &db,
        &order,
        &owner,
        json!({
            "id": order,
            "user_id": owner,
            "status": "PENDING",
            "order_type": "subscription",
            "payment_type": "",
            "payment_trade_no": "",
            "wallet_amount": 0.00000003,
            "out_trade_no": order,
            "plan_id": null,
            "__archive_v1": {"source":"src","inventory_status":"NONE","wallet_hold_id":null}
        }),
    )
    .await;
    sqlx::query("INSERT INTO legacy_order_inventory(id,kind,plan_id,inventory_status,reserved_us,consumed_us,released_us) VALUES(?,'order',NULL,'NONE',NULL,NULL,NULL)")
        .bind(&order)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE legacy_stock_manifest SET orders=1")
        .execute(&db)
        .await
        .unwrap();

    let user = login(&app, &owner).await;
    let (status, body) = api(
        &app,
        "POST",
        &format!("payment/orders/{order}/cancel"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(
        (status, body["reason"].as_str()),
        (503, Some("ORDER_CANCELLATION_UNAVAILABLE"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_cancellations")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn order_with_legacy_refund_evidence_is_not_cancelled() {
    let (dir, app, db) = fixture().await;
    certify_order_source(&db, 1).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&owner)
        .bind(format!("{owner}@example.test"))
        .execute(&db)
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    import_order(
        dir.path(),
        &db,
        &order,
        &owner,
        json!({
            "id": order,
            "user_id": owner,
            "status": "PENDING",
            "order_type": "subscription",
            "payment_type": "",
            "payment_trade_no": "",
            "out_trade_no": order,
            "plan_id": null,
            "__archive_v1": {"source":"src","inventory_status":"NONE","wallet_hold_id":null}
        }),
    )
    .await;
    sqlx::query("INSERT INTO legacy_order_inventory(id,kind,plan_id,inventory_status,reserved_us,consumed_us,released_us) VALUES(?,'order',NULL,'NONE',NULL,NULL,NULL)")
        .bind(&order)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE legacy_stock_manifest SET orders=1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_payment_refunds VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,NULL)")
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(&order)
        .bind(&owner)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind("src")
        .bind("pending")
        .bind("CNY")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00000000")
        .bind("0.00000000")
        .bind("0.00000000")
        .bind("0.00000000")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00")
        .bind("0.00000000")
        .bind("0.00000000")
        .bind("0.00000000")
        .bind(Option::<i64>::None)
        .bind(Option::<i64>::None)
        .bind(1_i64)
        .bind(1_i64)
        .execute(&db)
        .await
        .unwrap();

    let user = login(&app, &owner).await;
    let (status, body) = api(
        &app,
        "POST",
        &format!("payment/orders/{order}/cancel"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(
        (status, body["reason"].as_str()),
        (503, Some("ORDER_CANCELLATION_UNAVAILABLE"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_cancellations")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn pending_order_with_payment_evidence_stays_pending_without_provider_query() {
    let (dir, app, db) = fixture().await;
    certify_order_source(&db, 1).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&owner)
        .bind(format!("{owner}@example.test"))
        .execute(&db)
        .await
        .unwrap();
    let order = uuid::Uuid::now_v7().to_string();
    import_order(
        dir.path(),
        &db,
        &order,
        &owner,
        json!({
            "id": order,
            "user_id": owner,
            "status": "PENDING",
            "order_type": "subscription",
            "payment_type": "",
            "payment_trade_no": "",
            "paid_at": "2026-11-21T00:00:00Z",
            "out_trade_no": order,
            "plan_id": null,
            "__archive_v1": {"source":"src","inventory_status":"NONE","wallet_hold_id":null}
        }),
    )
    .await;
    sqlx::query("INSERT INTO legacy_order_inventory(id,kind,plan_id,inventory_status,reserved_us,consumed_us,released_us) VALUES(?,'order',NULL,'NONE',NULL,NULL,NULL)")
        .bind(&order)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE legacy_stock_manifest SET orders=1")
        .execute(&db)
        .await
        .unwrap();
    let user = login(&app, &owner).await;
    let (status, body) = api(
        &app,
        "POST",
        &format!("payment/orders/{order}/cancel"),
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(
        (status, body["reason"].as_str()),
        (503, Some("PAYMENT_PROVIDER_QUERY_UNAVAILABLE"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM order_cancellations")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}
