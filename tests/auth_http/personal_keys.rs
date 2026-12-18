use super::*;

#[tokio::test]
async fn edit_key_partial_fields_authorization_and_concurrent_edits() {
    let (_dir, app, db) = fixture().await;
    let b = login(&app, "b").await;
    let a = login(&app, "a").await;
    let jwt = b["access_token"].as_str();
    let admin = a["access_token"].as_str();
    let group: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let initial=api(&app,"POST","keys",Some(json!({"name":"original","group_id":group,"expires_in_days":2,"quota":10,"ip_whitelist":["192.0.2.1"],"ip_blacklist":["2001:db8::1"]})),jwt).await.1;
    let id = initial["data"]["id"].as_str().unwrap();
    let path = format!("keys/{id}");
    let edit = |v| api(&app, "PUT", &path, Some(v), jwt);
    assert_eq!(api(&app, "PUT", &path, Some(json!({})), None).await.0, 401);
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"name":"other"})), admin)
            .await
            .1["reason"],
        "INSUFFICIENT_PERMISSIONS"
    );
    let unchanged=edit(json!({"name":"","group_id":null,"status":"","expires_at":null,"quota":null,"reset_quota":false})).await;
    assert_eq!(unchanged.0, 200);
    assert_eq!(
        unchanged.1["data"]["updated_at"],
        initial["data"]["updated_at"]
    );
    for invalid in [
        json!({"status":"expired"}),
        json!({"rate_limit_1d":-1}),
        json!({"ip_whitelist":["bad"]}),
        json!({"expires_at":"not-a-date"}),
        json!({"group_ids":[""]}),
        json!({"group_ids":[group,"other"]}),
        json!({"group_id":group,"group_ids":["other"]}),
    ] {
        assert_eq!(edit(invalid).await.0, 400);
    }
    sqlx::query("UPDATE groups SET is_exclusive=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        edit(json!({"name":"should roll back","group_id":group}))
            .await
            .1["reason"],
        "GROUP_NOT_ALLOWED"
    );
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["name"],
        "original"
    );
    let (a, b) = tokio::join!(
        edit(json!({"quota":0,"expires_at":"","ip_whitelist":[]})),
        edit(json!({"name":"New <name>","status":"inactive","rate_limit_5h":3.45}))
    );
    assert_eq!((a.0, b.0), (200, 200));
    let data = api(&app, "GET", &path, None, jwt).await.1;
    for (field, v) in [
        ("name", json!("New &lt;name&gt;")),
        ("status", json!("inactive")),
        ("group_id", json!(group)),
        ("quota", json!(0)),
        ("rate_limit_5h", json!(3.45)),
        ("expires_at", Value::Null),
        ("ip_blacklist", json!(["2001:db8::1"])),
    ] {
        assert_eq!(data["data"][field], v);
    }
    assert!(data["data"]["ip_whitelist"].is_null());
    assert!(data["data"]["key"] == initial["data"]["key"]);
    assert_eq!(
        edit(json!({"group_ids":[]})).await.1["data"]["group_id"],
        Value::Null
    );
    sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES('b',?)")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let bound =
        edit(json!({"group_id":group,"status":"active","expires_at":"2034-02-03T11:00:00+03:00"}))
            .await
            .1;
    assert_eq!(bound["data"]["group"]["id"], group);
    assert!(
        bound["data"]["expires_at"]
            .as_str()
            .unwrap()
            .starts_with("2034-02-03T08:00:00")
    );
    // PUT's legacy slice pointer stays present after the fixed Go handler normalizes it.
    assert_eq!(
        edit(json!({"group_ids":[group]})).await.1["data"]["group_id"],
        Value::Null
    );
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 200);
    assert_eq!(edit(json!({"name":"revive"})).await.0, 404);
}

#[tokio::test]
async fn edit_and_retry_preserve_original_receipt_and_unrelated_meter_write() {
    let (_dir, app, db) = fixture().await;
    let user = login(&app, "b").await;
    let jwt = user["access_token"].as_str();
    let create = || {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/keys")
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("idempotency-key", "edit-replay")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"initial"}"#))
            .unwrap();
        app.clone().oneshot(req)
    };
    let response = create().await.unwrap();
    assert_eq!(response.status(), 200);
    let original = to_bytes(response.into_body(), 8192).await.unwrap();
    let v: Value = serde_json::from_slice(&original).unwrap();
    let id = v["data"]["id"].as_str().unwrap();
    let path = format!("keys/{id}");
    let fields: String =
        sqlx::query_scalar("SELECT original_fields FROM key_create_receipts WHERE key_id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!fields.contains(v["data"]["key"].as_str().unwrap()));
    // Exercise the v10 receipt lazy backfill with a genuine, decryptable key.
    sqlx::query("UPDATE key_create_receipts SET original_fields=NULL")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER no_meter_clobber BEFORE UPDATE OF quota_used,usage_5h,usage_1d,usage_7d ON personal_keys WHEN NEW.name<>OLD.name BEGIN SELECT RAISE(ABORT,'unexpected meter write'); END").execute(&db).await.unwrap();
    let (edit, meter) = tokio::join!(
        api(&app, "PUT", &path, Some(json!({"name":"after"})), jwt),
        sqlx::query("UPDATE personal_keys SET quota_used='7.125' WHERE id=?")
            .bind(id)
            .execute(&db)
    );
    assert_eq!(edit.0, 200);
    assert_eq!(meter.unwrap().rows_affected(), 1);
    let now = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(now["data"]["name"], "after");
    assert_eq!(now["data"]["quota_used"].to_string(), "7.125");
    let replay = create().await.unwrap();
    assert_eq!(replay.headers()["x-idempotency-replayed"], "true");
    let r: Value =
        serde_json::from_slice(&to_bytes(replay.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(r["data"]["name"], "initial");
    assert!(r["data"]["key"] == v["data"]["key"]);
    assert_eq!(api(&app, "DELETE", &path, None, jwt).await.0, 200);
    assert_eq!(create().await.unwrap().status(), 404);
}

#[tokio::test]
async fn key_edit_resets_only_requested_meter_and_reactivates_conditionally() {
    let (_dir, app, db) = fixture().await;
    let b = login(&app, "b").await;
    let jwt = b["access_token"].as_str();
    let created = api(&app, "POST", "keys", Some(json!({"name":"meter"})), jwt)
        .await
        .1;
    let id = created["data"]["id"].as_str().unwrap();
    let path = format!("keys/{id}");
    let edit = |v| api(&app, "PUT", &path, Some(v), jwt);
    assert_eq!(edit(json!({"rate_limit_5h":5})).await.0, 200);
    sqlx::query("UPDATE personal_keys SET status='quota_exhausted',quota_used='999999999999.00000001', usage_5h='2.00000001',window_5h_us=unixepoch()*1000000,usage_1d='3',window_1d_us=(unixepoch()-86400)*1000000,usage_7d='4',window_7d_us=unixepoch()*1000000 WHERE id=?").bind(id).execute(&db).await.unwrap();
    let equal = edit(serde_json::from_str(r#"{"quota":999999999999.00000001}"#).unwrap())
        .await
        .1;
    assert_eq!(equal["data"]["status"], "quota_exhausted");
    assert_eq!(
        equal["data"]["quota_used"].to_string(),
        "999999999999.00000001"
    );
    assert_eq!(equal["data"]["usage_5h"].to_string(), "2.00000001");
    assert!(equal["data"]["reset_5h_at"].is_string());
    assert_eq!(equal["data"]["usage_1d"], 0);
    assert!(equal["data"].get("reset_1d_at").is_none());
    assert!(equal["data"]["window_1d_start"].is_string());
    let larger = edit(
        serde_json::from_str(r#"{"quota":999999999999.00000002,"reset_rate_limit_usage":true}"#)
            .unwrap(),
    )
    .await
    .1;
    assert_eq!(larger["data"]["status"], "active");
    assert_eq!(larger["data"]["quota_used"], equal["data"]["quota_used"]);
    for w in ["5h", "1d", "7d"] {
        assert_eq!(larger["data"][format!("usage_{w}")], 0);
        assert!(larger["data"][format!("window_{w}_start")].is_null());
        assert!(larger["data"].get(format!("reset_{w}_at")).is_none());
    }
    sqlx::query("UPDATE personal_keys SET status='expired', usage_7d='7',window_7d_us=unixepoch()*1000000 WHERE id=?").bind(id).execute(&db).await.unwrap();
    let past = edit(json!({"expires_at":"2001-01-01T00:00:00Z","reset_quota":true}))
        .await
        .1;
    assert_eq!(past["data"]["status"], "expired");
    assert_eq!(past["data"]["quota_used"], 0);
    assert_eq!(past["data"]["usage_7d"], 7);
    assert_eq!(
        edit(json!({"expires_at":""})).await.1["data"]["status"],
        "active"
    );
    assert_eq!(
        edit(json!({"status":"inactive","reset_quota":true}))
            .await
            .1["data"]["status"],
        "inactive"
    );
}

#[tokio::test]
async fn idempotency_race_limits_and_filtered_pagination() {
    let (_dir, app, db) = fixture().await;
    let creds = login(&app, "b").await;
    let jwt = creds["access_token"].as_str();
    let submit = |name: &'static str| {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/keys")
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("idempotency-key", "test-retry")
            .header("content-type", "application/json")
            .body(Body::from(json!({"name":name}).to_string()))
            .unwrap();
        app.clone().oneshot(req)
    };
    let (a, b) = tokio::join!(submit("Alpha"), submit("Alpha"));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!((a.status().as_u16(), b.status().as_u16()), (200, 200));
    assert_ne!(
        a.headers().contains_key("x-idempotency-replayed"),
        b.headers().contains_key("x-idempotency-replayed")
    );
    assert!(
        to_bytes(a.into_body(), 8192).await.unwrap()
            == to_bytes(b.into_body(), 8192).await.unwrap()
    );
    assert_eq!(submit("changed").await.unwrap().status(), 409);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT creates FROM key_create_limits WHERE user_id='b'")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    for bad in [
        json!({"name":"bad","group_ids":["one","two"]}),
        json!({"name":"bad","group_ids":[" "]}),
        json!({"name":"bad","group_id":"b","group_ids":["a"]}),
        json!({"name":"bad","quota":-1}),
        json!({"name":"bad","ip_blacklist":["192.0.2.0/33"]}),
    ] {
        assert_eq!(api(&app, "POST", "keys", Some(bad), jwt).await.0, 400);
    }
    sqlx::query("UPDATE key_create_limits SET creates=59 WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let new = || api(&app, "POST", "keys", Some(json!({"name":"Beta"})), jwt);
    let (a, b) = tokio::join!(new(), new());
    let mut status = [a.0, b.0];
    status.sort();
    assert_eq!(status, [200, 429]);
    let filtered = api(
        &app,
        "GET",
        "keys?status=active&search=a&limit=1&page=2&sort_by=name&sort_order=asc",
        None,
        jwt,
    )
    .await
    .1;
    assert_eq!(filtered["data"]["items"][0]["name"], "Beta");
    assert_eq!(filtered["data"]["pages"], 2);
    let key = filtered["data"]["items"][0]["key"].as_str().unwrap();
    assert!(key.starts_with("sk-") && key.len() == 67);
    sqlx::query("UPDATE key_create_limits SET collisions=19,collision_until=unixepoch()+20 WHERE user_id='b'").execute(&db).await.unwrap();
    let duplicate = || {
        api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":"duplicate","custom_key":key})),
            jwt,
        )
    };
    assert_eq!(duplicate().await.1["reason"], "API_KEY_EXISTS");
    assert_eq!(duplicate().await.1["reason"], "API_KEY_RATE_LIMITED");
}

#[tokio::test]
async fn personal_key_lifecycle_scope_and_recovery() {
    let (dir, app, db) = fixture().await;
    let owner = login(&app, "b").await;
    let other = login(&app, "a").await;
    let jwt = owner["access_token"].as_str();
    let admin = other["access_token"].as_str();
    let group: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let secret = format!("test-{}", uuid::Uuid::now_v7());
    let body = json!({"name":"Example <test>","custom_key":secret,"group_ids":[group],"ip_whitelist":["192.0.2.1"],"expires_in_days":2,"quota":12.375});
    assert_eq!(
        api(&app, "POST", "keys", Some(body.clone()), None).await.0,
        401
    );
    let (status, created) = api(&app, "POST", "keys", Some(body.clone()), jwt).await;
    assert_eq!(status, 200);
    let data = &created["data"];
    assert_eq!(data["group_id"], group);
    assert_eq!(data["name"], "Example &lt;test&gt;");
    assert!(data["key"].as_str() == Some(&secret));
    let path = format!("keys/{}", data["id"].as_str().unwrap());
    assert_eq!(
        api(&app, "POST", "keys", Some(body.clone()), jwt).await.1["reason"],
        "API_KEY_EXISTS"
    );
    assert_eq!(api(&app, "GET", &path, None, admin).await.0, 404);
    assert_eq!(api(&app, "DELETE", &path, None, admin).await.0, 403);
    assert_eq!(
        api(&app, "GET", "keys?user_id=b", None, admin).await.1["data"]["total"],
        0
    );
    let search = format!("keys?search={}&page_size=1", &secret[10..18].to_uppercase());
    let page = api(&app, "GET", &search, None, jwt).await.1;
    assert_eq!(page["data"]["total"], 1);
    assert_eq!(page["data"]["items"][0]["group"]["id"], group);
    let live = dir.path().join("app.sqlite");
    let key = live.with_added_extension("session-key");
    let snap = dir.path().join("snapshot");
    easyapi::backup::snapshot(&live, &snap, &key).await.unwrap();
    for file in [&live, &snap, &live.with_added_extension("sqlite-wal")] {
        if file.exists() {
            assert!(
                !std::fs::read(file)
                    .unwrap()
                    .windows(secret.len())
                    .any(|w| w == secret.as_bytes())
            );
        }
    }
    let target = dir.path().join("recovery");
    easyapi::backup::restore(&snap, &target, &key)
        .await
        .unwrap();
    let restored = easyapi::router(
        easyapi::Store::open_with_key(&target.join("easyapi.sqlite"), Some(&key))
            .await
            .unwrap(),
    );
    assert_eq!(api(&restored, "GET", &path, None, jwt).await.0, 401);
    let fresh = login(&restored, "b").await;
    assert!(
        api(
            &restored,
            "GET",
            &path,
            None,
            fresh["access_token"].as_str()
        )
        .await
        .1["data"]["key"]
            .as_str()
            == Some(&secret)
    );
    assert_eq!(
        api(&app, "DELETE", &path, None, jwt).await.1["data"]["message"],
        "API key deleted successfully"
    );
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    assert_eq!(
        api(&app, "GET", "keys", None, jwt).await.1["data"]["total"],
        0
    );
    sqlx::query("UPDATE groups SET is_exclusive=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", "keys", Some(body.clone()), jwt).await.1["reason"],
        "GROUP_NOT_ALLOWED"
    );
    sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES('b',?)")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", "keys", Some(body), jwt).await.0, 200);
}
