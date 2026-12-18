use super::*;

const BASE: &str = "admin/subscriptions";
const LIVE: &str = "00000000-0000-4000-8000-0000000000aa";
const G: &str = "10000000-0000-4000-8000-0000000000bb";
const REVOKED: &str = "00000000-0000-4000-8000-0000000000cc";

#[tokio::test]
async fn scoped_subscription_reader_preserves_terms_without_nested_admin_records() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'sub@example.test','fixture','user')")
        .bind(&owner)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE user_subscriptions SET user_id=? WHERE id=?")
        .bind(&owner)
        .bind(LIVE)
        .execute(&db)
        .await
        .unwrap();
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let (status,key) = api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"sub reader","enabled":true,"policy":{"global_permissions":["subscriptions.read"]}})),jwt).await;
    assert_eq!(status, 200);
    let call = async |method: &str, path: &str| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        (status, body["data"].clone())
    };
    for (path, pointer) in [
        (format!("{BASE}?status=revoked"), "/items/0"),
        (format!("{BASE}/{LIVE}"), ""),
        (
            format!("admin/groups/{G}/subscriptions?page=2&page_size=1"),
            "/items/0",
        ),
        (format!("admin/users/{owner}/subscriptions"), "/0"),
    ] {
        let (status, data) = call("GET", &path).await;
        assert_eq!(status, 200);
        let (_, full) = api(&app, "GET", &path, None, jwt).await;
        let original = full["data"].pointer(pointer).unwrap();
        let allowed = [
            "id",
            "user_id",
            "group_id",
            "starts_at",
            "expires_at",
            "status",
            "daily_window_start",
            "weekly_window_start",
            "monthly_window_start",
            "daily_usage_usd",
            "weekly_usage_usd",
            "monthly_usage_usd",
            "created_at",
            "updated_at",
            "revoked_at",
            "assigned_by",
            "assigned_at",
            "notes",
        ];
        let expected: serde_json::Map<_, _> = original
            .as_object()
            .unwrap()
            .iter()
            .filter(|(field, _)| allowed.contains(&field.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert_eq!(data.pointer(pointer), Some(&Value::Object(expected)));
        assert_eq!(data.get("total"), full["data"].get("total"));
    }
    let progress = format!("{BASE}/{LIVE}/progress");
    let (status, result) = call("GET", &progress).await;
    assert_eq!(status, 200);
    assert_eq!(result["id"], LIVE);
    assert_eq!(result["group_name"], "Main");
    assert_eq!(call("GET", &format!("{BASE}/pending")).await.0, 403);
    assert_eq!(call("POST", &format!("{BASE}/{LIVE}/revoke")).await.0, 403);
}

async fn seed(db: &sqlx::SqlitePool) {
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO groups(id,name,platform) VALUES('10000000-0000-4000-8000-0000000000bb','Main','openai'),('other','Other','anthropic'); INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,assigned_at_us,assigned_by,notes,created_at_us,deleted_at) VALUES('00000000-0000-4000-8000-0000000000aa','b','10000000-0000-4000-8000-0000000000bb','active',1,9,3,'a','memo',1,NULL),('00000000-0000-4000-8000-0000000000cc','b','10000000-0000-4000-8000-0000000000bb','active',2,4100000000000000,3,NULL,NULL,2,4),('suspended','a','other','suspended',1,8,3,NULL,NULL,3,NULL),('current','a','10000000-0000-4000-8000-0000000000bb','active',1,4100000000000000,3,NULL,NULL,4,NULL); INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) SELECT 'card'||key,'00000000-0000-4000-8000-0000000000cc',value,'10000000-0000-4000-8000-0000000000bb','available',1,4100000000000000,'manual','cards','batch',key,1,1 FROM json_each('[\"b\",\"a\"]');").execute(db).await.unwrap();
}

#[tokio::test]
async fn user_subscription_list_is_unpaged_and_loads_only_group_edges() {
    let owner = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'scoped@example.test','fixture','user')").bind(owner).execute(&db).await.unwrap();
    sqlx::query("UPDATE user_subscriptions SET user_id=? WHERE id IN (?,?,'suspended')")
        .bind(owner)
        .bind(LIVE)
        .bind(REVOKED)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("admin/users/{owner}/subscriptions?page_size=1&status=active");
    let ordinary = login(&app, "b").await;
    let session = login_only(&app, "a").await;
    let token = session["access_token"].as_str();
    for (auth, status) in [
        (None, 401),
        (ordinary["access_token"].as_str(), 403),
        (token, 423),
    ] {
        assert_eq!(api(&app, "GET", &path, None, auth).await.0, status);
    }
    admin_compliance::acknowledge_fixture(&app, token).await;
    let (status, result) = api(&app, "GET", &path, None, token).await;
    assert_eq!(status, 200);
    let rows = result["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], "suspended");
    let term = &rows[1];
    assert_eq!(term["id"], LIVE);
    assert_eq!(term["group"]["id"], G);
    assert_eq!(term["status"], "expired");
    assert_eq!(term["assigned_by"], "a");
    assert_eq!(term["notes"], "memo");
    assert!(term.get("user").is_none() && term.get("assigned_by_user").is_none());
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("admin/users/{G}/subscriptions"),
            None,
            token
        )
        .await
        .1["data"],
        json!([])
    );
    assert_eq!(
        api(&app, "GET", "admin/users/bad/subscriptions", None, token)
            .await
            .1["message"],
        "Invalid user ID"
    );
}

#[tokio::test]
async fn group_subscription_page_excludes_revocations_and_limits_user_edges() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let path = format!("admin/groups/{G}/subscriptions");
    let admin = login_only(&app, "a").await;
    let token = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    for (auth, status) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (token, 423),
    ] {
        assert_eq!(api(&app, "GET", &path, None, auth).await.0, status);
    }
    admin_compliance::acknowledge_fixture(&app, token).await;
    let read = async |p: &str| api(&app, "GET", p, None, token).await;
    assert_eq!(
        read("admin/groups/no-id/subscriptions").await.1["message"],
        "Invalid group ID"
    );
    let (_, first) = read(&format!("{path}?limit=1&status=revoked&sort_order=asc")).await;
    assert_eq!(first["data"]["total"], 2);
    assert_eq!(first["data"]["pages"], 2);
    assert_eq!(first["data"]["items"][0]["id"], "current");
    let (_, second) = read(&format!("{path}?page_size=1&page=2")).await;
    let term = &second["data"]["items"][0];
    assert_eq!(term["id"], LIVE);
    assert_eq!(term["status"], "expired");
    assert_eq!(term["user"]["id"], "b");
    assert_eq!(term["group"]["id"], G);
    assert_eq!(term["assigned_by"], "a");
    assert!(term.get("assigned_by_user").is_none());
    assert_eq!(term["reset_cards"]["available_count"], 0);
    assert_eq!(
        read(&format!("admin/groups/{REVOKED}/subscriptions"))
            .await
            .1["data"],
        json!({"items":[],"page":1,"page_size":20,"pages":0,"total":0})
    );
}

#[tokio::test]
async fn list_and_detail_keep_admin_scope_and_distinct_status_contracts() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let session = login_only(&app, "a").await;
    let admin = session["access_token"].as_str();
    let session = login(&app, "b").await;
    let normal = session["access_token"].as_str();
    for path in [BASE.to_string(), format!("{BASE}/{LIVE}")] {
        for (token, status) in [(None, 401), (normal, 403), (admin, 423)] {
            assert_eq!(api(&app, "GET", &path, None, token).await.0, status);
        }
    }
    admin_compliance::acknowledge_fixture(&app, admin).await;
    let (s, r) = api(&app, "GET", BASE, None, admin).await;
    assert_eq!(s, 200);
    let p = &r["data"];
    assert_eq!(p["total"], 4);
    assert_eq!(p["pages"], 1);
    let rows = p["items"].as_array().unwrap();
    assert_eq!(rows[0]["id"], "current");
    let revoked = &rows[2];
    assert_eq!(revoked["status"], "revoked");
    assert_eq!(revoked["revoked_at"], "1970-01-01T00:00:00.000004Z");
    assert_eq!(revoked["reset_cards"]["available_count"], 1);
    assert_eq!(rows[3]["status"], "expired");
    let (s, r) = api(
        &app,
        "GET",
        &format!("{BASE}/{}", LIVE.to_uppercase()),
        None,
        admin,
    )
    .await;
    assert_eq!(s, 200);
    let detail = &r["data"];
    assert_eq!(detail["status"], "active");
    assert_eq!(detail["notes"], "memo");
    assert_eq!(detail["assigned_by_user"]["id"], "a");
    assert_eq!(detail["user"]["id"], "b");
    assert_eq!(detail["group"]["id"], G);
    for u in [&detail["user"], &detail["assigned_by_user"]] {
        for k in [
            "notes",
            "api_keys",
            "subscriptions",
            "password_hash",
            "totp_secret",
            "last_used_at",
        ] {
            assert!(u.get(k).is_none(), "{k}");
        }
    }
    assert_eq!(
        api(&app, "GET", &format!("{BASE}/{REVOKED}"), None, admin)
            .await
            .0,
        404
    );
    assert_eq!(
        api(&app, "GET", &format!("{BASE}/bad"), None, admin)
            .await
            .0,
        400
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", BASE, None, admin).await.0, 503);
}

#[tokio::test]
async fn filters_match_live_group_and_database_status_before_pagination() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let t = login(&app, "a").await;
    let token = t["access_token"].as_str();
    for (query, ids) in [
        ("status=active", vec!["current"]),
        ("status=revoked", vec![REVOKED]),
        ("status=expired", vec![LIVE]),
        ("status=suspended", vec!["suspended"]),
        ("platform=OPENAI", vec![]),
        ("user_id=ffffffff-ffff-4fff-8fff-ffffffffffff", vec![]),
        ("status=bad", vec![]),
        (
            "group_id=100000000000400080000000000000BB&sort_by=created_at&sort_order=asc",
            vec![LIVE, REVOKED, "current"],
        ),
        (
            "user_id=bad&group_id=invalid&limit=1&page=2&sort_by=expires_at&sort_order=asc",
            vec![LIVE],
        ),
    ] {
        let (s, r) = api(&app, "GET", &format!("{BASE}?{query}"), None, token).await;
        assert_eq!(s, 200, "{query}");
        assert_eq!(
            r["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ids,
            "{query}"
        );
    }
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id=?")
        .bind(G)
        .execute(&db)
        .await
        .unwrap();
    let (_, r) = api(&app, "GET", &format!("{BASE}?platform=openai"), None, token).await;
    assert_eq!(r["data"]["total"], 0);
    let (_, r) = api(&app, "GET", &format!("{BASE}?status=revoked"), None, token).await;
    assert_eq!(r["data"]["total"], 1);
    assert!(r["data"]["items"][0].get("group").is_none());
}

#[tokio::test]
async fn list_normalizes_windows_without_updating_usage_or_reviving_archived_people() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    sqlx::query("UPDATE user_subscriptions SET daily_usage='7.1234567891',daily_window_start_us=1, expires_at_us=200000000000,assigned_by='b' WHERE id=?")
        .bind(LIVE).execute(&db).await.unwrap();
    sqlx::query("UPDATE users SET deleted_at='2025-01-01T00:00:00Z' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (status, page) = api(&app, "GET", &format!("{BASE}?status=expired"), None, token).await;
    assert_eq!(status, 200);
    let item = &page["data"]["items"][0];
    assert_eq!(item["id"], LIVE);
    assert_eq!(item["daily_usage_points"], 0);
    assert!(item["daily_window_start"].is_null());
    let (status, detail) = api(&app, "GET", &format!("{BASE}/{LIVE}"), None, token).await;
    assert_eq!(status, 200);
    let raw = &detail["data"];
    assert_eq!(raw["daily_usage_points"].to_string(), "7.1234567891");
    assert_eq!(raw["daily_window_start"], "1970-01-01T00:00:00.000001Z");
    for row in [item, raw] {
        assert_eq!(row["user_id"], "b");
        assert_eq!(row["assigned_by"], "b");
        assert!(row.get("user").is_none() && row.get("assigned_by_user").is_none());
    }
    let (s, empty) = api(
        &app,
        "GET",
        &format!("{BASE}?status=unknown&page=9223372036854775807&page_size=1000"),
        None,
        token,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(empty["data"]["items"], json!([]));
    assert_eq!(empty["data"]["pages"], 0);
}
