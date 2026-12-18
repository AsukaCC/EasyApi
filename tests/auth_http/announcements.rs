use super::*;

#[tokio::test]
async fn announcement_keys_enforce_independent_permissions_and_preserve_actor() {
    let (_dir, app, _db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let keys = "admin/settings/admin-api-keys";
    let mut issued = Vec::new();
    for action in ["read", "write", "delete"] {
        let policy = json!({"global_permissions":[format!("announcements.{action}")]});
        let (status, key) = api(
            &app,
            "POST",
            keys,
            Some(json!({"name":action,"enabled":true,"policy":policy})),
            token,
        )
        .await;
        assert_eq!(status, 200);
        issued.push(key["data"].clone());
    }
    let call = |index: usize, method: &str, path: &str, body: Value| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}"))
            .header("x-api-key", issued[index]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        app.clone().oneshot(req)
    };
    let root = "admin/announcements";
    let payload = json!({"title":"Maintenance","content":"Scheduled","status":"active"});
    assert_eq!(
        call(0, "POST", root, payload.clone())
            .await
            .unwrap()
            .status(),
        403
    );
    let created = call(1, "POST", root, payload).await.unwrap();
    assert_eq!(created.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(created.into_body(), 65536).await.unwrap()).unwrap();
    let item = format!("{root}/{}", body["data"]["id"].as_str().unwrap());
    assert_eq!(body["data"]["created_by"], "a");
    let edited = call(1, "PUT", &item, json!({"title":"Updated"}))
        .await
        .unwrap();
    assert_eq!(edited.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(edited.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["data"]["updated_by"], "a");
    assert_eq!(body["data"]["title"], "Updated");
    for path in [root, &item, &format!("{item}/read-status")] {
        let read = call(0, "GET", path, Value::Null).await.unwrap();
        assert_eq!(read.status(), 200);
        let body: Value =
            serde_json::from_slice(&to_bytes(read.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(body, api(&app, "GET", path, None, token).await.1);
        for key in [1, 2] {
            assert_eq!(
                call(key, "GET", path, Value::Null).await.unwrap().status(),
                403
            );
        }
    }
    for index in [0, 1] {
        assert_eq!(
            call(index, "DELETE", &item, Value::Null)
                .await
                .unwrap()
                .status(),
            403
        );
    }
    assert_eq!(
        call(2, "PUT", &item, json!({"title":"Denied"}))
            .await
            .unwrap()
            .status(),
        403
    );
    let revoke = format!("{keys}/{}", issued[1]["item"]["id"].as_str().unwrap());
    assert_eq!(api(&app, "DELETE", &revoke, None, token).await.0, 200);
    assert_eq!(
        call(1, "PUT", &item, json!({"title":"Revoked"}))
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        call(2, "DELETE", &item, Value::Null)
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        call(0, "GET", &item, Value::Null).await.unwrap().status(),
        404
    );
}

#[tokio::test]
async fn panel_limits_follow_user_across_sessions_and_charge_heavy_before_dispatch() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let first = login(&app, "b").await;
    let second = login(&app, "b").await;
    let a = admin["access_token"].as_str();
    let b = first["access_token"].as_str();
    let b2 = second["access_token"].as_str();
    let config = "admin/settings/panel-rate-limit";
    let mut settings =
        json!({"enabled":true,"exempt_admin":true,"user_rpm":3,"heavy_rpm":1,"public_ip_rpm":0});
    assert_eq!(
        api(&app, "PUT", config, Some(settings.clone()), a).await.0,
        200
    );
    assert_eq!(api(&app, "GET", "usage", None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", "admin/announcements", None, b).await.0,
        403
    );
    assert_ne!(api(&app, "GET", "usage", None, b).await.0, 429);
    assert_eq!(api(&app, "GET", "usage/stats", None, b2).await.0, 429);
    assert_eq!(api(&app, "GET", "announcements", None, b2).await.0, 200);
    assert_eq!(api(&app, "GET", "auth/me", None, b).await.0, 429);
    assert_eq!(
        api(&app, "GET", "announcements/public", None, b).await.0,
        200
    );
    settings["exempt_admin"] = json!(false);
    settings["user_rpm"] = json!(1);
    assert_eq!(api(&app, "PUT", config, Some(settings), a).await.0, 200);
    assert_eq!(api(&app, "GET", "admin/compliance", None, a).await.0, 200);
    assert_eq!(
        api(&app, "GET", "admin/announcements", None, a).await.0,
        429
    );
    assert_eq!(api(&app, "GET", "auth/me", None, a).await.0, 429);
    assert_ne!(
        api(&app, "GET", "admin/payment/config", None, a).await.0,
        429
    );
}

#[tokio::test]
async fn old_rate_settings_keep_go_decoding_and_normalization() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let defaults = json!({"enabled":true,"exempt_admin":true,"user_rpm":240,"heavy_rpm":60,"public_ip_rpm":300});
    let zeros =
        json!({"enabled":false,"exempt_admin":false,"user_rpm":0,"heavy_rpm":0,"public_ip_rpm":0});
    for (raw, expected) in [
        (None, defaults.clone()),
        (Some(""), defaults.clone()),
        (Some("broken"), defaults.clone()),
        (Some(r#"{"user_rpm":"1"}"#), defaults),
        (Some("null"), zeros.clone()),
        (Some("{}"), zeros),
        (
            Some(
                r#"{"ENABLED":true,"enabled":null,"Public_IP_RPM":10,"public_ip_rpm":8,"heavy_rpm":-1,"user_rpm":100001}"#,
            ),
            json!({"enabled":true,"exempt_admin":false,"user_rpm":100000,"heavy_rpm":0,"public_ip_rpm":8}),
        ),
    ] {
        sqlx::query("UPDATE panel_settings SET panel_rate_limit_settings=?")
            .bind(raw)
            .execute(&db)
            .await
            .unwrap();
        let result = api(
            &app,
            "GET",
            "admin/settings/panel-rate-limit",
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!((result.0, &result.1["data"]), (200, &expected));
    }
}

#[tokio::test]
async fn public_settings_and_announcements_share_the_client_window() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let path = "admin/settings/panel-rate-limit";
    let token = admin["access_token"].as_str();
    let defaults = api(&app, "GET", path, None, token).await.1["data"].clone();
    assert_eq!(
        defaults,
        json!({"enabled":true,"user_rpm":240,"heavy_rpm":60,"public_ip_rpm":300,"exempt_admin":true})
    );
    let mut settings = defaults.clone();
    settings["public_ip_rpm"] = json!(1);
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(settings.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(&app, "PUT", path, Some(settings.clone()), token)
            .await
            .1["data"],
        settings
    );
    async fn visit(app: &Router, path: &str, peer: &str) -> axum::response::Response {
        let req = Request::builder()
            .uri(format!("/api/v1/{path}"))
            .extension(axum::extract::ConnectInfo(
                peer.parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    }
    assert_eq!(
        visit(&app, "settings/public", "192.0.2.1:80")
            .await
            .status(),
        200
    );
    let limited = visit(&app, "announcements/public", "192.0.2.1:90").await;
    assert_eq!(limited.status(), 429);
    assert!(
        (1..=60).contains(
            &limited.headers()["retry-after"]
                .to_str()
                .unwrap()
                .parse::<u64>()
                .unwrap()
        )
    );
    let error: Value =
        serde_json::from_slice(&to_bytes(limited.into_body(), 1024).await.unwrap()).unwrap();
    assert_eq!(
        error,
        json!({"code":"RATE_LIMITED","message":"Too many requests, please slow down and try again later"})
    );
    for peer in [
        "192.0.2.2:80",
        "127.0.0.1:80",
        "127.0.0.1:80",
        "[fe80::1]:80",
        "[fe80::1]:80",
    ] {
        assert_eq!(
            visit(&app, "announcements/public", peer).await.status(),
            200
        );
    }
    settings["heavy_rpm"] = json!(100001);
    assert_eq!(api(&app, "PUT", path, Some(settings), token).await.0, 400);
    let mut disabled = defaults;
    disabled["enabled"] = json!(false);
    assert_eq!(api(&app, "PUT", path, Some(disabled), token).await.0, 200);
    let (status, page) = api(
        &app,
        "GET",
        "admin/audit-logs?action=admin.settings.panel_rate_limit",
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    let events = page["data"]["items"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    for (event, expected) in events.iter().zip([200, 400, 200]) {
        assert_eq!(event["action"], "admin.settings.panel_rate_limit.update");
        assert_eq!(event["method"], "PUT");
        assert_eq!(event["path"], "/api/v1/admin/settings/panel-rate-limit");
        assert_eq!(event["status_code"], expected);
        assert_eq!(event["actor_user_id"], "a");
        assert_eq!(event["auth_method"], "jwt");
    }
    let (status, detail) = api(
        &app,
        "GET",
        &format!("admin/audit-logs/{}", events[1]["id"].as_str().unwrap()),
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    let input: Value =
        serde_json::from_str(detail["data"]["request_body"].as_str().unwrap()).unwrap();
    assert_eq!(input["heavy_rpm"], 100001);
    assert_eq!(
        visit(&app, "announcements/public", "192.0.2.1:90")
            .await
            .status(),
        200
    );
}

#[tokio::test]
async fn admin_read_status_pages_include_ineligible_users_and_preserve_receipts() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let a = admin["access_token"].as_str();
    let b = member["access_token"].as_str();
    let created=api(&app,"POST","admin/announcements",Some(json!({"title":"Target","content":"Hello","notify_mode":"popup","status":"active","targeting":{"any_of":[{"all_of":[{"type":"user","operator":"in","user_ids":["b"]}]}]}})),a).await;
    let id = created.1["data"]["id"].as_str().unwrap();
    let path = format!("admin/announcements/{id}/read-status");
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(api(&app, "GET", &path, None, b).await.0, 403);
    assert_eq!(
        api(&app, "POST", &format!("announcements/{id}/read"), None, b)
            .await
            .0,
        200
    );
    let all = api(&app, "GET", &path, None, a).await;
    assert_eq!(all.0, 200);
    let items = &all.1["data"]["items"];
    assert_eq!(items[0]["user_id"], "a");
    assert_eq!(items[0]["eligible"], false);
    assert!(items[0].get("read_at").is_none());
    assert_eq!(items[1]["user_id"], "b");
    assert_eq!(items[1]["eligible"], true);
    assert_eq!(items[1]["level"], 1);
    assert!(items[1]["read_at"].is_string());
    sqlx::query("UPDATE user_directory_profiles SET notes='pager test' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE wallet_balances SET bonus_balance='2.12345678' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let page = api(
        &app,
        "GET",
        &format!("{path}?sort_by=balance&sort_order=desc&page_size=1"),
        None,
        a,
    )
    .await
    .1;
    assert_eq!(page["data"]["pages"], 2);
    assert_eq!(page["data"]["items"][0]["balance"], json!(2.12345678));
    sqlx::query("UPDATE announcements SET status='archived' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let filtered = api(&app, "GET", &format!("{path}?search=PAGER"), None, a)
        .await
        .1;
    assert_eq!(filtered["data"]["total"], 1);
    assert_eq!(filtered["data"]["items"][0]["eligible"], false);
    assert_eq!(filtered["data"]["items"][0]["read_at"], items[1]["read_at"]);
    sqlx::query("UPDATE announcements SET notify_mode='silent' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, a).await.1["data"]["items"][0]["eligible"],
        true
    );
}

#[tokio::test]
async fn targeted_popup_requires_both_active_subscription_and_current_tier() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let list = || {
        api(
            &app,
            "GET",
            "announcements",
            None,
            member["access_token"].as_str(),
        )
    };
    let group: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let tier:String=sqlx::query_scalar("SELECT t.id FROM user_level_tiers t JOIN user_level_assignments a ON t.rule_id=a.rule_id WHERE a.user_id='b' AND t.sort_order=0").fetch_one(&db).await.unwrap();
    let target = json!({"any_of":[{"all_of":[{"type":"user","operator":"in","user_ids":["other"]}]},{"all_of":[{"type":"subscription","operator":"in","group_ids":[group]},{"type":"level","operator":"in","level_tier_ids":[tier]}]}]});
    sqlx::query("INSERT INTO announcements(id,title,content,status,notify_mode,created_at_us,updated_at_us,targeting) VALUES('one','Plan','Details','active','popup',0,0,?)").bind(target.to_string()).execute(&db).await.unwrap();
    assert_eq!(list().await.1["data"], json!([]));
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,status) VALUES('plan','b',?,0,4102444800000000,'active')").bind(group).execute(&db).await.unwrap();
    assert_eq!(list().await.1["data"][0]["id"], "one");
    sqlx::query("UPDATE user_subscriptions SET expires_at_us=1 WHERE id='plan'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"], json!([]));
    sqlx::query("UPDATE user_subscriptions SET expires_at_us=4102444800000000 WHERE id='plan'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_level_assignments WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(list().await.1["data"], json!([]));
}

#[tokio::test]
async fn user_announcements_filter_targets_and_keep_the_first_read_per_owner() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let a = admin["access_token"].as_str();
    let b = member["access_token"].as_str();
    let list = |token| api(&app, "GET", "announcements", None, token);
    assert_eq!(list(None).await.0, 401);
    let add = |body| api(&app, "POST", "admin/announcements", Some(body), a);
    let private = add(json!({"title":"Target","content":"Private","status":"active","notify_mode":"popup","targeting":{"any_of":[{"all_of":[{"type":"user","operator":"in","user_ids":["b"]},{"type":"balance","operator":"gte","value":0}]}]}})).await.1["data"]["id"].as_str().unwrap().to_owned();
    let shared = add(json!({"title":"All","content":"All","status":"active"}))
        .await
        .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(list(a).await.1["data"].as_array().unwrap().len(), 1);
    assert_eq!(list(b).await.1["data"].as_array().unwrap().len(), 2);
    let private_path = format!("announcements/{private}/read");
    assert_eq!(api(&app, "POST", &private_path, None, a).await.0, 404);
    let path = format!("announcements/{shared}/read");
    assert_eq!(api(&app, "POST", &path, None, b).await.0, 200);
    let read = list(b).await.1["data"][1].clone();
    assert_eq!(read["id"], shared);
    assert!(read["read_at"].is_string());
    assert_eq!(api(&app, "POST", &path, None, b).await.0, 200);
    assert_eq!(list(b).await.1["data"][1], read);
    assert!(list(a).await.1["data"][0].get("read_at").is_none());
    let unread = api(&app, "GET", "announcements?unread_only=YES", None, b)
        .await
        .1;
    assert_eq!(unread["data"].as_array().unwrap().len(), 1);
    assert_eq!(unread["data"][0]["id"], private);
    sqlx::query("UPDATE announcements SET status='archived' WHERE id=?")
        .bind(private)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &private_path, None, b).await.0, 404);
}

#[tokio::test]
async fn announcement_partial_edits_preserve_rules_and_do_not_lose_concurrent_updates() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let target = json!({"any_of":[{"all_of":[{"type":"user","operator":"in","user_ids":["b"]}]}]});
    let created=api(&app,"POST","admin/announcements",Some(json!({"title":"Initial","content":"Original","status":"active","notify_mode":"banner","starts_at":1,"ends_at":200,"targeting":target})),token).await;
    let item = &created.1["data"];
    let path = format!("admin/announcements/{}", item["id"].as_str().unwrap());
    let put = |body| api(&app, "PUT", &path, Some(body), token);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"title":"Denied"})),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (left, right) = tokio::join!(
        put(json!({"title":" Revised "})),
        put(json!({"content":" New ","ends_at":null}))
    );
    assert_eq!((left.0, right.0), (200, 200));
    let saved = api(&app, "GET", &path, None, token).await.1["data"].clone();
    for field in [
        "targeting",
        "starts_at",
        "ends_at",
        "created_by",
        "created_at",
        "id",
    ] {
        assert_eq!(saved[field], item[field]);
    }
    assert_eq!(saved["title"], "Revised");
    assert_eq!(saved["content"], "New");
    assert_eq!(
        put(json!({"starts_at":200,"content":"Discard"})).await.1["reason"],
        "ANNOUNCEMENT_TIME_RANGE_INVALID"
    );
    assert_eq!(api(&app, "GET", &path, None, token).await.1["data"], saved);
    let changed = put(json!({"starts_at":-1,"ends_at":0,"targeting":{}}))
        .await
        .1;
    assert_eq!(changed["data"]["starts_at"], "1969-12-31T23:59:59Z");
    assert!(changed["data"].get("ends_at").is_none());
    assert_eq!(
        api(&app, "GET", "announcements/public", None, None).await.1["data"][0]["id"],
        item["id"]
    );
    let silent = put(json!({"notify_mode":"silent","targeting":{"any_of":[{}]}}))
        .await
        .1;
    assert_eq!(silent["data"]["targeting"], json!({}));
    assert!(silent["data"].get("starts_at").is_none());
    assert_eq!(
        api(&app, "GET", "announcements/public", None, None).await.1["data"],
        json!([])
    );
}

#[tokio::test]
async fn admin_publishes_announcements_with_normalized_targeting_and_schedule() {
    let (_dir, app, _) = fixture().await;
    let path = "admin/announcements";
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let post = |body| {
        api(
            &app,
            "POST",
            path,
            Some(body),
            admin["access_token"].as_str(),
        )
    };
    let draft = json!({"title":" Draft ","content":" Text ","starts_at":20,"ends_at":10,"targeting":{"any_of":[{}]}});
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(draft.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, result) = post(draft).await;
    assert_eq!(status, 200);
    let item = &result["data"];
    assert_eq!(item["title"], "Draft");
    assert_eq!(item["content"], "Text");
    assert_eq!(item["created_by"], "a");
    assert_eq!(item["updated_by"], "a");
    assert_eq!(item["status"], "draft");
    assert_eq!(item["notify_mode"], "silent");
    assert_eq!(item["targeting"], json!({}));
    assert!(item.get("starts_at").is_none() && item.get("ends_at").is_none());
    let mut banner = json!({"title":"News","content":"Today","notify_mode":"banner","status":"active","starts_at":1});
    let (status, public) = post(banner.clone()).await;
    assert_eq!(status, 200);
    banner["targeting"] =
        json!({"any_of":[{"all_of":[{"type":" user ","operator":"in","user_ids":[" b ","b"]}]}]});
    let (status, targeted) = post(banner.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(
        targeted["data"]["targeting"]["any_of"][0]["all_of"][0]["user_ids"],
        json!(["b"])
    );
    assert_eq!(targeted["data"]["starts_at"], "1970-01-01T00:00:01Z");
    for (field, value, reason) in [
        (
            "targeting",
            json!({"any_of":[{}]}),
            "ANNOUNCEMENT_INVALID_TARGET",
        ),
        ("ends_at", json!(1), "ANNOUNCEMENT_TIME_RANGE_INVALID"),
        ("title", json!(" "), "ANNOUNCEMENT_TITLE_INVALID"),
    ] {
        let mut invalid = banner.clone();
        invalid[field] = value;
        let (status, response) = post(invalid).await;
        assert_eq!(status, 400);
        assert_eq!(response["reason"], reason);
    }
    let visible = api(&app, "GET", "announcements/public", None, None).await.1;
    assert_eq!(visible["data"].as_array().unwrap().len(), 1);
    assert_eq!(visible["data"][0]["id"], public["data"]["id"]);
}

#[tokio::test]
async fn admin_deletes_only_selected_announcement_and_can_retry() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let id = "00000000-0000-4000-8000-0000000000ab";
    let path = format!("admin/announcements/{}", id.replace('-', "").to_uppercase());
    sqlx::query("INSERT INTO announcements(id,title,content,status,notify_mode,created_at_us,updated_at_us) VALUES (?,'Selected','Body','active','banner',0,0),('retained','Other','Other','active','banner',0,0)")
        .bind(id).execute(&db).await.unwrap();
    assert_eq!(api(&app, "DELETE", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "DELETE", &path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let item = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(item.0, 200);
    assert_eq!(item.1["data"]["id"], id);
    assert_eq!(item.1["data"]["status"], "active");
    for method in ["GET", "DELETE"] {
        let invalid = api(&app, method, "admin/announcements/oops", None, jwt).await;
        assert_eq!(
            invalid,
            (400, json!({"code":400,"message":"Invalid announcement ID"}))
        );
    }
    for _ in 0..2 {
        let deleted = api(&app, "DELETE", &path, None, jwt).await;
        assert_eq!(
            deleted,
            (
                200,
                json!({"code":0,"message":"success","data":{"message":"Announcement deleted successfully"}})
            )
        );
    }
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await,
        (
            404,
            json!({"code":404,"message":"announcement not found","reason":"ANNOUNCEMENT_NOT_FOUND"})
        )
    );
    let remaining = api(&app, "GET", "announcements/public", None, None).await.1;
    assert_eq!(remaining["data"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["data"][0]["id"], "retained");
}

#[tokio::test]
async fn admin_announcement_directory_filters_sorts_and_returns_preview_fields() {
    let (_dir, app, db) = fixture().await;
    let path = "admin/announcements";
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let query = |path| api(&app, "GET", path, None, admin["access_token"].as_str());
    let (status, empty) = query(path).await;
    assert_eq!(status, 200);
    assert_eq!(
        empty["data"],
        json!({"items":[],"page":1,"page_size":20,"pages":1,"total":0})
    );
    sqlx::raw_sql(r#"INSERT INTO announcements
      (id,title,content,status,notify_mode,targeting,starts_at_us,created_by,updated_by,created_at_us,updated_at_us)
      VALUES ('a','Archived','New instructions','archived','silent',NULL,NULL,NULL,NULL,1,1),
      ('b','Private','50% SAMPLE','draft','popup','{"any_of":[{"all_of":[{"type":"user","operator":"in","user_ids":["b"]}]}]}',1,'a','a',1,2),
      ('c','Other','50X sample','draft','banner','{"any_of":[]}',NULL,NULL,NULL,1,3)"#).execute(&db).await.unwrap();
    let list = query("admin/announcements?search=%25%20sample&status=draft")
        .await
        .1;
    assert_eq!(list["data"]["total"], 1);
    assert_eq!(
        list["data"]["items"][0],
        json!({
          "id":"b","title":"Private","content":"50% SAMPLE","status":"draft","notify_mode":"popup",
          "targeting":{"any_of":[{"all_of":[{"type":"user","operator":"in","user_ids":["b"]}]}]},
          "starts_at":"1970-01-01T00:00:00.000001Z","created_at":"1970-01-01T00:00:00.000001Z",
          "updated_at":"1970-01-01T00:00:00.000002Z","created_by":"a","updated_by":"a"
        })
    );
    let page = query("admin/announcements?sort_by=starts_at&sort_order=asc&limit=1&page=2")
        .await
        .1;
    assert_eq!(page["data"]["items"][0]["id"], "a");
    assert_eq!(page["data"]["pages"], 3);
    let fallback = query("admin/announcements?sort_by=unknown&sort_order=asc")
        .await
        .1;
    assert_eq!(fallback["data"]["items"][0]["id"], "c");
    assert_eq!(fallback["data"]["items"][0]["targeting"], json!({}));
}

#[tokio::test]
async fn public_banners_filter_after_active_limit_and_omit_private_fields() {
    let (_dir, app, db) = fixture().await;
    let list = || api(&app, "GET", "announcements/public", None, None);
    let (status, empty) = list().await;
    assert_eq!(status, 200);
    assert_eq!(empty["data"], json!([]));
    sqlx::raw_sql(r#"INSERT INTO announcements
        (id,title,content,status,notify_mode,targeting,starts_at_us,ends_at_us,created_at_us,updated_at_us)
        VALUES ('a','First','a','active','banner',NULL,NULL,NULL,0,1000000),
        ('b','Second','b','active','banner','{"any_of":[]}',1,4102444800000000,0,0),
        ('c','Private','c','active','banner','{"any_of":[{"all_of":[]}]}',NULL,NULL,0,0),
        ('d','Expired','d','active','banner',NULL,NULL,0,0,0),
        ('e','Scheduled','e','active','banner',NULL,4102444800000000,NULL,0,0),
        ('f','Draft','f','draft','banner',NULL,NULL,NULL,0,0),
        ('g','Popup','g','active','popup',NULL,NULL,NULL,0,0)"#)
        .execute(&db).await.unwrap();
    let (status, visible) = list().await;
    assert_eq!(status, 200);
    assert_eq!(
        visible["data"],
        json!([
            {"id":"b","title":"Second","content":"b","notify_mode":"banner","starts_at":"1970-01-01T00:00:00.000001Z","ends_at":"2100-01-01T00:00:00Z","created_at":"1970-01-01T00:00:00Z","updated_at":"1970-01-01T00:00:00Z"},
            {"id":"a","title":"First","content":"a","notify_mode":"banner","created_at":"1970-01-01T00:00:00Z","updated_at":"1970-01-01T00:00:01Z"}
        ])
    );
    sqlx::query("WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<200)
        INSERT INTO announcements(id,title,content,status,notify_mode,starts_at_us,created_at_us,updated_at_us)
        SELECT printf('z%03d',n),'Silent','Dashboard','active','silent',4102444800000000,0,0 FROM seq")
        .execute(&db).await.unwrap();
    assert_eq!(list().await.1["data"], json!([]));
}
