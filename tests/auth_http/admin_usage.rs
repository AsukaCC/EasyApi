use super::{Body, Request, ServiceExt, Value, api, fixture, json, login, to_bytes};

const REG: &str = "admin/usage";
const ADMIN: &str = "admin/accounts/admin-usage";

#[tokio::test]
async fn today_stats_aggregate_archived_account_prices_and_all_four_token_counts() {
    use serde_json::json;
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    let path = format!("admin/accounts/{id}/today-stats");
    let batch = "admin/accounts/today-stats/batch";
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 503);
    sqlx::raw_sql(
        "INSERT INTO installation(singleton) VALUES(1);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',2,1,1,'0','0','0');
        INSERT INTO legacy_admin_usage_manifest VALUES(1,'source',2);",
    )
    .execute(&db)
    .await
    .unwrap();
    let source_account = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','grok','oauth')").bind(&id).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO account_import_origins VALUES('source',?,?,zeroblob(32),'{}')")
        .bind(&source_account)
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    for (row, stamp) in [("today", now), ("before", 1)] {
        sqlx::query("INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc) VALUES(?,'b',?,'fixture',1,0,0,?,?)")
            .bind(row).bind(stamp).bind(json!({"account_id":source_account,"input_tokens":3,"output_tokens":4,"cache_creation_tokens":5,"cache_read_tokens":6,"total_cost":2,"actual_cost":1}).to_string())
            .bind(r#"{"account_stats_cost":1.5,"account_rate_multiplier":0.25}"#).execute(&db).await.unwrap();
    }
    let expected = json!({"requests":1,"tokens":18,"cost":0.375,"standard_cost":2,"user_cost":1});
    let (status, single) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(single["data"], expected);
    let report_path = format!("admin/accounts/{id}/stats?days=1");
    let (status, report) = api(&app, "GET", &report_path, None, jwt).await;
    assert_eq!(status, 200);
    let data = &report["data"];
    assert_eq!(data["history"].as_array().unwrap().len(), 1);
    assert_eq!(data["history"][0]["cost"], 2);
    assert_eq!(data["history"][0]["account_cost"], json!(0.375));
    assert_eq!(
        data["history"][0]["actual_cost"],
        data["history"][0]["user_cost"]
    );
    assert_eq!(data["summary"]["total_cost"], json!(0.375));
    assert_eq!(data["summary"]["total_user_cost"], 1);
    assert_eq!(data["summary"]["actual_days_used"], 1);
    assert_eq!(data["summary"]["today"]["tokens"], 18);
    assert_eq!(
        data["summary"]["highest_cost_day"],
        data["summary"]["highest_request_day"]
    );
    assert_eq!(data["models"][0]["model"], "fixture");
    assert_eq!(data["models"][0]["cache_read_tokens"], 6);
    assert_eq!(data["endpoints"][0]["endpoint"], "unknown");
    assert_eq!(data["upstream_endpoints"][0]["total_tokens"], 18);
    let absent = uuid::Uuid::now_v7().to_string();
    let (status, rows) = api(
        &app,
        "POST",
        batch,
        Some(json!({"account_ids":[absent,id,id,""]})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(rows["data"]["stats"][&id], expected);
    assert_eq!(rows["data"]["stats"][&absent]["requests"], 0);
    assert_eq!(rows["data"]["stats"].as_object().unwrap().len(), 2);
    use super::{Body, Request, ServiceExt};
    let conditional = |token: &str, etag: &str| {
        Request::post(format!("/api/v1/{batch}"))
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .header("if-none-match", etag)
            .body(Body::from(json!({"account_ids":[id,absent]}).to_string()))
            .unwrap()
    };
    let cached = app
        .clone()
        .oneshot(conditional(jwt.unwrap(), "\"stale\""))
        .await
        .unwrap();
    assert_eq!(cached.headers()["x-snapshot-cache"], "hit");
    let weak = format!("W/{}", cached.headers()["etag"].to_str().unwrap());
    assert_eq!(
        app.clone()
            .oneshot(conditional(jwt.unwrap(), &weak))
            .await
            .unwrap()
            .status(),
        304
    );
    let member = login(&app, "b").await;
    assert_eq!(
        app.oneshot(conditional(member["access_token"].as_str().unwrap(), &weak))
            .await
            .unwrap()
            .status(),
        403
    );
}

#[tokio::test]
async fn admin_archive_requires_matching_source_and_all_rows_without_hiding_user_history() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let token = a["access_token"].as_str();
    sqlx::raw_sql(r#"INSERT INTO installation(singleton) VALUES(1);
        INSERT INTO legacy_usage_manifest VALUES(1,'source',1,1,1,'0','0','0');
        INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc) VALUES('arch','b',1,'historical',1,0,0,'{"id":"arch","user_id":"b","model":"historical","account_id":"account"}');"#).execute(&db).await.unwrap();
    let path = format!("{REG}?scope=all");
    for change in [
        None,
        Some("INSERT INTO legacy_admin_usage_manifest VALUES(1,'other',1)"),
        Some("UPDATE legacy_admin_usage_manifest SET source_id='source',records=2"),
        Some("UPDATE legacy_admin_usage_manifest SET records=1"),
    ] {
        if let Some(sql) = change {
            sqlx::query(sql).execute(&db).await.unwrap();
        }
        assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
        assert_eq!(
            api(&app, "GET", "usage", None, b["access_token"].as_str())
                .await
                .0,
            200
        );
    }
    sqlx::raw_sql(r#"UPDATE legacy_usage_history SET admin_doc='{"account":{"id":"account","name":"fixture","private":"redact"},"private":"redact"}'; UPDATE users SET deleted_at='then' WHERE id='b'"#).execute(&db).await.unwrap();
    let (s, v) = api(&app, "GET", &path, None, token).await;
    assert_eq!(s, 200);
    let row = &v["data"]["items"][0];
    assert_eq!(row["user"]["deleted_at"], "then");
    assert_eq!(
        row["account"],
        serde_json::json!({"id":"account","name":"fixture"})
    );
    assert!(!row.to_string().contains("redact"));
}

#[tokio::test]
async fn admin_usage_list_and_stats_keep_request_owners_and_pagination_scopes() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let token = a["access_token"].as_str();
    for base in [REG, ADMIN] {
        for suffix in ["", "/stats"] {
            let path = format!("{base}{suffix}");
            assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
            assert_eq!(
                api(&app, "GET", &path, None, b["access_token"].as_str())
                    .await
                    .0,
                403
            );
            assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
        }
    }
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acc','provider','anthropic','apikey');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) SELECT id,id,'fixture','{}','archived','now','now' FROM users;").execute(&db).await.unwrap();
    for (id, u) in [(1, "a"), (2, "b"), (3, "b"), (4, "b")] {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost,requested_model,duration_ms) VALUES(?,?,?,'acc',randomblob(32),zeroblob(32),1,'sent',100000000,2500,1,0,'UTC','0.00000006',1,'settled',unixepoch()*1000000,1,1,'0.00000600','0.00000600','requested',11)")
            .bind(uuid::Uuid::from_u128(id).to_string()).bind(u).bind(u).execute(&db).await.unwrap();
    }
    let get = async |path: String| {
        let (s, v) = api(&app, "GET", &path, None, token).await;
        assert_eq!(s, 200, "{path}: {v}");
        v["data"].clone()
    };
    // Use explicit dates so the upstream second-resolution rolling end cannot change the key.
    let range = "start_date=2000-01-01&end_date=2099-01-01";
    let card = async |base: &str, extra: &str| {
        let req = Request::get(format!("/api/v1/{base}/stats?{range}{extra}"))
            .header("authorization", format!("Bearer {}", token.unwrap()))
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let status = res.headers()["x-usage-stats-cache"]
            .to_str()
            .unwrap()
            .to_owned();
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
        (status, body["data"].clone())
    };
    let (miss, initial) = card(REG, "&model=requested").await;
    assert_eq!(miss, "miss");
    assert_eq!(initial["total_requests"], 3);
    assert_eq!(
        card(REG, "&model=requested&page=2").await,
        ("hit".into(), initial.clone())
    );
    sqlx::query("UPDATE message_calls SET duration_ms=22 WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let (bypass, fresh) = card(REG, "&model=requested&nocache=YES").await;
    assert_eq!(bypass, "bypass");
    assert_eq!(fresh["average_duration_ms"].as_f64(), Some(22.0));
    assert_eq!(card(REG, "&model=requested").await, ("hit".into(), initial));
    assert_eq!(
        card(ADMIN, "&model=requested&scope=regular").await.1["total_requests"],
        1
    );
    assert_eq!(
        card(REG, "&model=%20requested").await.1["total_requests"],
        0
    );
    sqlx::query("UPDATE message_calls SET duration_ms=11 WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let list = get(REG.to_string()).await;
    assert_eq!(list["total"], 3);
    assert_eq!(list["items"][0]["user"]["email"], "b@example.test");
    let (status,key) = api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"usage reader","enabled":true,"policy":{"global_permissions":["usage.read"]}})),token).await;
    assert_eq!(status, 200);
    let scoped = async |path: &str| {
        let req = Request::get(format!("/api/v1/{path}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
        (status, body["data"].clone())
    };
    let (status, flat) = scoped(REG).await;
    assert_eq!(status, 200);
    assert_eq!(flat["total"], list["total"]);
    let row = &flat["items"][0];
    for field in [
        "id",
        "user_id",
        "account_id",
        "api_key_id",
        "actual_cost",
        "account_rate_multiplier",
    ] {
        assert_eq!(row[field], list["items"][0][field]);
    }
    for hidden in [
        "account",
        "api_key",
        "group",
        "user",
        "subscription",
        "account_billed_points",
        "requested_reasoning_effort",
    ] {
        assert!(row.get(hidden).is_none());
    }
    assert_eq!(row.get("upstream_reasoning_effort"), Some(&Value::Null));
    assert_eq!(row.get("upstream_model_mismatch"), Some(&Value::Null));
    assert_eq!(
        scoped("admin/usage/stats?scope=all").await,
        (200, get("admin/usage/stats?scope=all".into()).await)
    );
    for denied in [
        ADMIN,
        "admin/usage/search-users",
        "admin/usage/reconciliation",
    ] {
        assert_eq!(scoped(denied).await.0, 403);
    }
    let user = uuid::Uuid::now_v7();
    for (query, period) in [("", "month"), ("?period=", ""), ("?period=week", "week")] {
        assert_eq!(
            scoped(&format!("admin/users/{user}/usage{query}")).await,
            (
                200,
                json!({"period":period,"total_requests":0,"total_cost":0,"total_tokens":0,"avg_duration_ms":0})
            )
        );
    }
    assert_eq!(scoped("admin/users/invalid/usage").await.0, 400);
    let page = get(format!("{REG}?scope=all&page_size=1")).await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["pages"], 2);
    assert_eq!(
        get(format!("{REG}?scope=all&page_size=1&exact_total=true")).await["total"],
        4
    );
    let admin = get(format!("{ADMIN}?scope=regular")).await;
    assert_eq!(admin["total"], 1);
    let row = &admin["items"][0];
    assert_eq!(row["user_id"], "a");
    assert_eq!(
        row["account"],
        serde_json::json!({"id":"acc","name":"provider"})
    );
    assert_eq!(row["account_rate_multiplier"], serde_json::json!(0.25));
    assert_eq!(row["upstream_model"], "sent");
    assert!(row.get("upstream_model_mismatch").is_none());
    let same = get(format!(
        "{REG}?scope=all&request_id={}",
        row["request_id"].as_str().unwrap()
    ))
    .await;
    assert_eq!(same["total"], 1);
    for (path, count) in [(REG, 3), (ADMIN, 1)] {
        let v = get(format!("{path}/stats")).await;
        assert_eq!(v["total_requests"], count);
        assert_eq!(v["total_tokens"], count * 2);
        assert_eq!(v["endpoint_paths"][0]["requests"], count);
    }
    let v = get(format!("{REG}/stats?scope=all")).await;
    assert_eq!(v["total_actual_cost"].as_f64(), Some(0.000024));
    assert_eq!(v["total_account_cost"].as_f64(), Some(0.000006));
    for i in 0..4 {
        let row = get(format!(
            "{REG}?scope=ALL&exact_total=true&sort_by=model&sort_order=asc&limit=1&page={}",
            i + 1
        ))
        .await;
        assert_eq!(
            row["items"][0]["id"],
            uuid::Uuid::from_u128(i + 1).to_string()
        );
    }
    sqlx::query("UPDATE message_calls SET response_model=CASE WHEN user_id='a' THEN 'SENT' ELSE 'other' END WHERE id<>?").bind(uuid::Uuid::from_u128(4).to_string()).execute(&db).await.unwrap();
    for (value, n) in [("true", 2), ("false", 1)] {
        let f = format!("?scope=all&upstream_model_mismatch={value}");
        assert_eq!(get(format!("{REG}{f}")).await["total"], n);
        let s = get(format!("{REG}/stats{f}&request_id=ignored")).await;
        assert_eq!(s["total_requests"], n);
        assert_eq!(s["endpoints"][0]["requests"], 4);
    }
    assert_eq!(
        get(format!("{ADMIN}/stats?scope=invalid&start_date=invalid")).await["total_requests"],
        1
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{REG}/stats?start_date=invalid&end_date=2026-01-01"),
            None,
            token
        )
        .await
        .0,
        400
    );
    for q in [
        "scope=bad",
        "exact_total=no",
        "user_id=no",
        "upstream_model_mismatch=no",
    ] {
        assert_eq!(
            api(&app, "GET", &format!("{REG}?{q}"), None, token).await.0,
            400
        );
    }
    sqlx::query("UPDATE users SET role='admin' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get(REG.into()).await["total"], 0);
    assert_eq!(get(ADMIN.into()).await["total"], 4);
}

#[tokio::test]
async fn admin_usage_picker_only_returns_display_fields_and_archived_users() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let token = a["access_token"].as_str();
    let uid = uuid::Uuid::from_u128(777).to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'")
        .bind(&uid).bind(format!("{uid}@example.test")).execute(&db).await.unwrap();
    let owner = login(&app, &uid).await;
    let create_key = async |name: &str, fragment: &str| {
        let (status, created) = api(
            &app,
            "POST",
            "keys",
            Some(json!({
                "name":name, "custom_key":format!("{}-{}", fragment, uuid::Uuid::now_v7())
            })),
            owner["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        created["data"]["id"].as_str().unwrap().to_owned()
    };
    let display_id = create_key("Promo_Key", "SyntheticOwner").await;
    create_key("second", "SyntheticOwner").await;
    let removed = create_key("removed", "SyntheticRevoked").await;
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("keys/{removed}"),
            None,
            owner["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    sqlx::query("UPDATE users SET email='Archived@example.test',deleted_at='then' WHERE id=?")
        .bind(&uid)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE user_directory_profiles SET notes='Référence [42]' WHERE user_id=?")
        .bind(&uid)
        .execute(&db)
        .await
        .unwrap();
    let (status, created) = api(&app, "POST", "admin/settings/admin-api-keys",
        Some(json!({"name":"full usage","enabled":true,"policy":{"full_access":true},"confirm_full_access":true})), token).await;
    assert_eq!(status, 200);
    for base in [REG, ADMIN] {
        let request = Request::get(format!(
            "/api/v1/{base}/search-users?q=R%C3%89F%C3%89RENCE%20%5B42%5D"
        ))
        .header("x-api-key", created["data"]["key"].as_str().unwrap())
        .body(Body::empty())
        .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 200);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap())
                .unwrap();
        let expected = if base == REG {
            json!([{"id":uid,"email":"Archived@example.test","deleted":true}])
        } else {
            json!([])
        };
        assert_eq!(body["data"], expected);
        for suffix in ["search-api-keys", "search-users"] {
            let path = format!("{base}/{suffix}?q=archived");
            assert_eq!(
                api(&app, "GET", &path, None, b["access_token"].as_str())
                    .await
                    .0,
                403
            );
        }
        for (fragment, matches_owner) in [("syntheticOWNER", true), ("syntheticrevoked", false)] {
            let (status, result) = api(
                &app,
                "GET",
                &format!("{base}/search-users?q={fragment}"),
                None,
                token,
            )
            .await;
            assert_eq!(status, 200);
            let expected = if matches_owner && base == REG {
                json!([{"id":uid,"email":"Archived@example.test","deleted":true}])
            } else {
                json!([])
            };
            assert_eq!(result["data"], expected);
        }
        let (s, v) = api(
            &app,
            "GET",
            &format!("{base}/search-api-keys?q=PROMO_&user_id={uid}"),
            None,
            token,
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(
            v["data"],
            serde_json::json!([{"id":display_id,"name":"Promo_Key","user_id":uid}])
        );
        let (s, v) = api(
            &app,
            "GET",
            &format!("{base}/search-users?q=ARCHIVED"),
            None,
            token,
        )
        .await;
        assert_eq!(s, 200);
        assert_eq!(
            v["data"],
            if base == REG {
                serde_json::json!([{"id":uid,"email":"Archived@example.test","deleted":true}])
            } else {
                serde_json::json!([])
            }
        );
    }
    // Apply the 30-user cap to the combined result after deduplicating matching keys.
    sqlx::query("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<31)
        INSERT INTO users(id,email,password_hash,role)
        SELECT printf('picker-%02d',i),printf('z%02d-syntheticowner@example.test',i),'unused','user' FROM n")
        .execute(&db).await.unwrap();
    let (status, found) = api(
        &app,
        "GET",
        &format!("{REG}/search-users?q=syntheticowner"),
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    let picked = found["data"].as_array().unwrap();
    assert_eq!(picked.len(), 30);
    assert_eq!(picked[0]["id"], uid);
    assert_eq!(picked[29]["id"], "picker-29");
}
