use super::*;

#[tokio::test]
async fn promo_preview_limits_each_resolved_client() {
    let (_dir, app, db) = fixture().await;
    let app = app.layer(axum::Extension(
        "10.0.0.0/8".parse::<easyapi::TrustedProxies>().unwrap(),
    ));
    let call = |peer: &str, forwarded: &str, custom: &str| {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/validate-promo-code")
            .extension(axum::extract::ConnectInfo(
                peer.parse::<std::net::SocketAddr>().unwrap(),
            ))
            .header("content-type", "application/json")
            .header("x-forwarded-for", forwarded)
            .header("x-fixture-client", custom)
            .body(Body::from(r#"{"code":"sample"}"#))
            .unwrap();
        app.clone().oneshot(req)
    };
    let proxy = "10.0.0.1:8080";
    let direct = "192.0.2.10:8080";
    for _ in 0..10 {
        assert_eq!(call(proxy, "192.0.2.1", "").await.unwrap().status(), 200);
        assert_eq!(call(direct, "192.0.2.1", "").await.unwrap().status(), 200);
    }
    assert_eq!(call(proxy, "192.0.2.1", "").await.unwrap().status(), 429);
    assert_eq!(call(proxy, "192.0.2.2", "").await.unwrap().status(), 200);
    assert_eq!(call(direct, "192.0.2.2", "").await.unwrap().status(), 429);
    sqlx::query(r#"INSERT INTO forwarded_ip_settings VALUES('api_key_acl_trust_forwarded_ip','true'),('forwarded_client_ip_headers','["X-Fixture-Client"]') ON CONFLICT(name) DO UPDATE SET value=excluded.value"#)
        .execute(&db).await.unwrap();
    assert_eq!(
        call(proxy, "192.0.2.2", "192.0.2.1")
            .await
            .unwrap()
            .status(),
        429
    );
    assert_eq!(
        call(proxy, "192.0.2.1", "192.0.2.3")
            .await
            .unwrap()
            .status(),
        200
    );
}

#[tokio::test]
async fn legacy_promo_amounts_are_read_exactly_without_rewriting_history() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO promo_codes(id,code,bonus_amount,bonus_validity_days,max_uses,used_count,status,created_us,updated_us) VALUES(?,'legacy','12.5',90,0,1,'active',1,1)")
        .bind(&id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO promo_code_usages(id,promo_code_id,user_id,bonus_amount,used_us) VALUES('receipt',?,'a','3',1)")
        .bind(&id).execute(&db).await.unwrap();
    let path = format!("admin/promo-codes/{id}");
    for (url, pointer, expected) in [
        (
            "admin/promo-codes?sort_by=bonus_amount",
            "/data/items/0/bonus_amount",
            "12.50000000",
        ),
        (path.as_str(), "/data/bonus_amount", "12.50000000"),
        (
            &format!("{path}/usages"),
            "/data/items/0/bonus_amount",
            "3.00000000",
        ),
    ] {
        let (status, reply) = api(&app, "GET", url, None, token).await;
        assert_eq!(status, 200);
        assert_eq!(reply.pointer(pointer).unwrap().to_string(), expected);
    }
    let preview = || {
        api(
            &app,
            "POST",
            "auth/validate-promo-code",
            Some(json!({"code":"legacy"})),
            None,
        )
    };
    let (status, reply) = preview().await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"]["bonus_amount"].to_string(), "12.50000000");
    let stored: (String, String) = sqlx::query_as("SELECT p.bonus_amount,u.bonus_amount FROM promo_codes p JOIN promo_code_usages u ON p.id=u.promo_code_id WHERE p.id=?")
        .bind(&id).fetch_one(&db).await.unwrap();
    assert_eq!(stored, ("12.5".into(), "3".into()));
    sqlx::query("UPDATE promo_codes SET bonus_amount='1.000000001' WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
    assert_eq!(preview().await.0, 503);
}

#[tokio::test]
async fn promo_usage_page_retains_receipts_when_a_user_is_archived() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let code = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO promo_codes(id,code,bonus_amount,bonus_validity_days,max_uses,used_count,status,created_us,updated_us) VALUES(?,'usage','9.00000000',90,0,2,'active',1,1)").bind(&code).execute(&db).await.unwrap();
    for (id, owner, time) in [("01", "a", 200), ("02", "b", 100)] {
        sqlx::query("INSERT INTO promo_code_usages(id,promo_code_id,user_id,bonus_amount,used_us) VALUES(?,?,?,'1.23456789',?)").bind(id).bind(&code).bind(owner).bind(time).execute(&db).await.unwrap();
    }
    let path = format!("admin/promo-codes/{code}/usages?limit=1");
    assert_eq!(
        api(&app, "GET", &path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, first) = api(&app, "GET", &path, None, token).await;
    assert_eq!(status, 200);
    let item = &first["data"]["items"][0];
    assert_eq!(item["id"], "02");
    assert_eq!(item["user"]["email"], "b@example.test");
    assert!(item["user"].get("notes").is_none());
    assert!(item["user"].get("password_hash").is_none());
    assert_eq!(first["data"]["pages"], 2);
    sqlx::query("UPDATE users SET deleted_at='2025-01-01T00:00:00Z' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let archived = api(&app, "GET", &path, None, token).await.1;
    let item = &archived["data"]["items"][0];
    assert_eq!(item["user_id"], "b");
    assert_eq!(item["bonus_amount"], json!(1.23456789));
    assert_eq!(item["used_at"], "1970-01-01T00:00:00.0001Z");
    assert!(item.get("user").is_none());
    assert_eq!(
        api(&app, "GET", &format!("{path}&page=2"), None, token)
            .await
            .1["data"]["items"][0]["id"],
        "01"
    );
    let empty = api(
        &app,
        "GET",
        &format!("admin/promo-codes/{}/usages", uuid::Uuid::now_v7()),
        None,
        token,
    )
    .await;
    assert_eq!(empty.0, 200);
    assert_eq!(empty.1["data"]["items"], json!([]));
    assert_eq!(empty.1["data"]["pages"], 1);
}

#[tokio::test]
async fn admin_can_create_edit_disable_and_remove_a_promo() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/promo-codes";
    let body =
        json!({"code":"  spring  ","bonus_amount":1.23456789,"max_uses":3,"expires_at":1900000000});
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(body.clone()),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    sqlx::query(
        "INSERT INTO registration_settings VALUES('bonus_balance_default_validity_days','117')",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, created) = api(&app, "POST", path, Some(body), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(created["data"]["code"], "SPRING");
    assert_eq!(created["data"]["bonus_validity_days"], 117);
    let id = created["data"]["id"].as_str().unwrap();
    let item = format!("{path}/{id}");
    sqlx::query("UPDATE promo_codes SET used_count=1 WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let (status, edited) = api(
        &app,
        "PUT",
        &item,
        Some(json!({"bonus_amount":0,"status":"disabled","expires_at":0,"used_count":0})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert!(edited["data"]["expires_at"].is_null());
    assert_eq!(edited["data"]["used_count"], 1);
    assert_eq!(edited["data"]["bonus_validity_days"], 117);
    assert_eq!(
        api(
            &app,
            "POST",
            "auth/validate-promo-code",
            Some(json!({"code":"spring"})),
            None
        )
        .await
        .1["data"]["error_code"],
        "PROMO_CODE_DISABLED"
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            &item,
            Some(json!({"status":"active","max_uses":-1})),
            jwt
        )
        .await
        .0,
        400
    );
    for _ in 0..2 {
        assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    }
    assert_eq!(api(&app, "GET", &item, None, jwt).await.0, 404);
    let (_, generated) = api(&app, "POST", path, Some(json!({"bonus_amount":3})), jwt).await;
    let code = generated["data"]["code"].as_str().unwrap();
    assert_eq!(code.len(), 16);
    assert!(
        code.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase())
    );
    let (status, page) = api(
        &app,
        "GET",
        "admin/audit-logs?action=admin.promo_codes",
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let events = page["data"]["items"].as_array().unwrap();
    assert_eq!(events.len(), 6);
    for (event, (action, status)) in events.iter().rev().zip([
        ("create", 200),
        ("update", 200),
        ("update", 400),
        ("delete", 200),
        ("delete", 200),
        ("create", 200),
    ]) {
        assert_eq!(event["actor_user_id"], "a");
        assert_eq!(event["auth_method"], "jwt");
        assert_eq!(event["action"], format!("admin.promo_codes.{action}"));
        assert_eq!(event["status_code"], status);
        if action == "create" {
            assert_eq!(event["path"], "/api/v1/admin/promo-codes");
        } else {
            assert_eq!(event["path"], "/api/v1/admin/promo-codes/:id");
            assert_eq!(event["extra"]["params"]["id"], id);
        }
    }
    let first = events.last().unwrap();
    let (status, detail) = api(
        &app,
        "GET",
        &format!("admin/audit-logs/{}", first["id"].as_str().unwrap()),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let body: Value =
        serde_json::from_str(detail["data"]["request_body"].as_str().unwrap()).unwrap();
    assert_eq!(body["code"], "***");
    assert_eq!(body["max_uses"], 3);
}

#[tokio::test]
async fn admin_promo_list_and_detail_preserve_dates_amounts_and_permissions() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let path = "admin/promo-codes";
    let ids = [
        uuid::Uuid::now_v7().to_string(),
        uuid::Uuid::now_v7().to_string(),
    ];
    for (id, code, amount, expires) in [
        (&ids[0], "April%One", "999999999999.12345679", None),
        (
            &ids[1],
            "APRIL%Two",
            "999999999999.12345678",
            Some(1_000_001_i64),
        ),
    ] {
        sqlx::query("INSERT INTO promo_codes(id,code,bonus_amount,bonus_validity_days,max_uses,used_count,status,expires_us,created_us,updated_us) VALUES(?,?,?,17,3,1,'active',?,1,1)").bind(id).bind(code).bind(amount).bind(expires).execute(&db).await.unwrap();
    }
    assert_eq!(
        api(&app, "GET", path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (_, reply) = api(
        &app,
        "GET",
        &format!(
            "{path}?status=active&search=april%25&limit=1&sort_by=bonus_amount&sort_order=asc"
        ),
        None,
        token,
    )
    .await;
    assert_eq!(reply["data"]["total"], 2);
    assert_eq!(reply["data"]["pages"], 2);
    assert_eq!(reply["data"]["items"][0]["id"], ids[1]);
    let (_, detail) = api(&app, "GET", &format!("{path}/{}", ids[1]), None, token).await;
    assert_eq!(detail["data"]["expires_at"], "1970-01-01T00:00:01.000001Z");
    assert_eq!(detail["data"]["notes"], "");
    assert_eq!(
        detail["data"]["bonus_amount"].to_string(),
        "999999999999.12345678"
    );
    let (_, by_expiry) = api(
        &app,
        "GET",
        &format!("{path}?sort_by=expires_at&sort_order=desc"),
        None,
        token,
    )
    .await;
    assert_eq!(by_expiry["data"]["items"][0]["id"], ids[0]);
    let (code, missing) = api(
        &app,
        "GET",
        &format!("{path}/{}", uuid::Uuid::now_v7()),
        None,
        token,
    )
    .await;
    assert_eq!(code, 404);
    assert_eq!(missing["reason"], "PROMO_CODE_NOT_FOUND");
}

#[tokio::test]
async fn registration_promo_preview_keeps_exact_amount_and_does_not_consume_uses() {
    let (_dir, app, db) = fixture().await;
    let path = "auth/validate-promo-code";
    sqlx::query("INSERT INTO promo_codes(id,code,bonus_amount,bonus_validity_days,max_uses,used_count,status,created_us,updated_us) VALUES('a','Summer','1.12345678',90,1,0,'active',1,1)").execute(&db).await.unwrap();
    for _ in 0..2 {
        let (status, reply) =
            api(&app, "POST", path, Some(json!({"code":"  sUmMeR "})), None).await;
        assert_eq!(status, 200);
        assert_eq!(
            reply["data"],
            json!({"valid":true,"bonus_amount":1.12345678})
        );
    }
    for (update, reason) in [
        ("UPDATE promo_codes SET used_count=1", "PROMO_CODE_MAX_USED"),
        (
            "UPDATE promo_codes SET status='disabled'",
            "PROMO_CODE_DISABLED",
        ),
        ("UPDATE promo_codes SET expires_us=1", "PROMO_CODE_EXPIRED"),
    ] {
        sqlx::query(update).execute(&db).await.unwrap();
        assert_eq!(
            api(&app, "POST", path, Some(json!({"code":"Summer"})), None)
                .await
                .1["data"]["error_code"],
            reason
        );
    }
    assert_eq!(
        api(&app, "POST", path, Some(json!({"code":"unknown"})), None)
            .await
            .1["data"]["error_code"],
        "PROMO_CODE_NOT_FOUND"
    );
    assert_eq!(api(&app, "POST", path, Some(json!({})), None).await.0, 400);
    sqlx::query("INSERT INTO registration_settings VALUES('promo_code_enabled','false')")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", path, Some(json!({})), None).await.1["data"]["error_code"],
        "PROMO_CODE_DISABLED"
    );
}
