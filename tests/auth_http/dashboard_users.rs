use super::{api, fixture, login};
use serde_json::json;

const ROOT: &str = "admin/dashboard";
const DAYS: &str = "start_date=2026-03-08&end_date=2026-03-08&timezone=America%2FNew_York";

// Run the real worker against a queued window and wait for its committed cursor.
pub(super) async fn aggregate_fixture(
    dir: &tempfile::TempDir,
    db: &sqlx::SqlitePool,
    start: i64,
    end: i64,
) {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO dashboard_aggregation_jobs(scope,start_us,cursor_us,end_us,scheduled)
        VALUES('Asia/Shanghai/native',?1,?1,?2,0) RETURNING id",
    )
    .bind(start)
    .bind(end)
    .fetch_one(db)
    .await
    .unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let worker = tokio::spawn(async move {
        store
            .run_dashboard_aggregation(chrono_tz::Asia::Shanghai)
            .await
    });
    let done = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM dashboard_aggregation_jobs WHERE id=?)",
        )
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    worker.abort();
    let _ = worker.await;
    done.unwrap();
}

#[tokio::test]
async fn overview_keeps_global_entities_role_usage_and_standalone_contract() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let path = "admin/dashboard/stats?scope=invalid&user_id=bad";
    for (t, code) in [
        (None, 401),
        (b["access_token"].as_str(), 403),
        (a["access_token"].as_str(), 503),
    ] {
        assert_eq!(api(&app, "GET", path, None, t).await.0, code);
    }
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) SELECT id,id,'anthropic','apikey' FROM users;
        INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status) SELECT id,zeroblob(64),zeroblob(32),id,0,1,1,10000,1,CASE id WHEN 'a' THEN 'error' ELSE 'active' END FROM users;
        INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at,status) SELECT id,id,'fixture',randomblob(32),zeroblob(64),'{}','then','then',CASE id WHEN 'a' THEN 'inactive' ELSE 'active' END FROM users;
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost,duration_ms) SELECT id||x,id,id,id,randomblob(32),zeroblob(32),1,'m',100000000,2500,1,0,'UTC','0',1,'settled',CASE x WHEN 0 THEN (unixepoch()-86400)*1000000 ELSE unixepoch()*1000000 END,9,2,'0.04000000','0.01000000',CASE x WHEN 0 THEN NULL ELSE 12 END FROM users CROSS JOIN (SELECT 0 x UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4 UNION ALL SELECT 5);").execute(&db).await.unwrap();
    let end: i64 = sqlx::query_scalar("SELECT (unixepoch()+1)*1000000")
        .fetch_one(&db)
        .await
        .unwrap();
    aggregate_fixture(&_dir, &db, end - 2 * 86_400_000_000, end).await;
    let get = async |p: &str| {
        let (s, v) = api(&app, "GET", p, None, a["access_token"].as_str()).await;
        assert_eq!(s, 200, "{v}");
        v["data"].clone()
    };
    let v = get(path).await;
    for (key, n) in [
        ("total_requests", 6),
        ("today_requests", 5),
        ("total_tokens", 66),
        ("today_tokens", 55),
        ("rpm", 1),
        ("tpm", 11),
        ("hourly_active_users", 1),
        ("active_users", 1),
        ("total_users", 1),
        ("today_new_users", 1),
        ("total_api_keys", 2),
        ("active_api_keys", 1),
        ("total_accounts", 2),
        ("normal_accounts", 1),
        ("error_accounts", 1),
    ] {
        assert_eq!(v[key], n, "{key}");
    }
    assert_eq!(v["average_duration_ms"].as_f64(), Some(10.));
    assert_eq!(v["total_actual_cost"].as_f64(), Some(0.06));
    assert!(v.get("total_account_cost").is_none() && v.get("today_account_cost").is_none());
    assert!(v["uptime"].is_u64() && !v["stats_updated_at"].as_str().unwrap().is_empty());
    for (p, n) in [
        ("admin/dashboard/snapshot-v2?scope=all", 12),
        ("admin/accounts/admin-usage/snapshot?scope=all", 6),
    ] {
        let res = get(&format!(
            "{p}&start_date=2000-01-01&end_date=2000-01-01&model=absent"
        ))
        .await;
        let stats = &res["stats"];
        assert_eq!(stats["total_requests"], n);
        assert_eq!(stats["total_accounts"], 2);
        assert_eq!(stats["total_account_cost"].as_f64(), Some(n as f64 / 100.));
        assert!(res.get("trend").is_none());
        assert_eq!(stats["stats_updated_at"], "");
        assert_eq!(stats["stats_stale"], false);
    }
    sqlx::raw_sql("UPDATE upstream_account_data SET rate_limited_at=unixepoch(),rate_limit_reset_at=unixepoch()+90,overload_until=unixepoch()-1 WHERE account_id='b'; UPDATE upstream_account_data SET overload_until=unixepoch()+90 WHERE account_id='a';").execute(&db).await.unwrap();
    let v = get(path).await;
    assert_eq!(v["ratelimit_accounts"], 1);
    assert_eq!(v["overload_accounts"], 1);
    assert_eq!(v["normal_accounts"], 1);
}

#[tokio::test]
async fn homepage_limits_and_repeated_hour_follow_original_queries() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','p','anthropic','apikey');
        WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<55) INSERT INTO users(id,email,password_hash,role) SELECT printf('u%02d',x),printf('u%02d@example.test',x),'fixture','user' FROM n;
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) SELECT id,id,'fixture','{}','then','then','then' FROM users WHERE id GLOB 'u*';
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) SELECT k.id||h,k.id,k.id,'p',randomblob(32),zeroblob(32),1,'m',100000000,10000,1,0,'UTC','0',1,'settled',(unixepoch('2026-11-01T05:10:00Z')+h*3600)*1000000,1,0,'0.00000000','0.00000000' FROM personal_keys k CROSS JOIN (SELECT 0 h UNION ALL SELECT 1);").execute(&db).await.unwrap();
    let get = async |path: &str, q: &str| {
        let(s,r)=api(&app,"GET",&format!("{ROOT}/{path}?start_date=2026-11-01&end_date=2026-11-01&timezone=America%2FNew_York&{q}"),None,admin["access_token"].as_str()).await;
        assert_eq!(s, 200);
        r["data"].clone()
    };
    for (limit, ranking, trend, snapshot) in [
        ("51", 50, 51, 12),
        ("13", 13, 13, 13),
        ("bad", 12, 12, 12),
        ("0", 12, 12, 12),
    ] {
        let r = get("users-ranking", &format!("limit={limit}")).await;
        assert_eq!(r["total_requests"], 110);
        assert_eq!(r["ranking"].as_array().unwrap().len(), ranking);
        assert_eq!(
            get("users-trend", &format!("limit={limit}")).await["trend"]
                .as_array()
                .unwrap()
                .len(),
            trend
        );
        assert_eq!(get("snapshot-v2",&format!("include_stats=false&include_trend=false&include_model_stats=false&include_users_trend=true&users_trend_limit={limit}")).await["users_trend"].as_array().unwrap().len(),snapshot);
    }
    let r = get("users-trend", "granularity=hour&limit=12").await;
    let rows = r["trend"].as_array().unwrap();
    assert_eq!(rows.len(), 23 * 12);
    for (i, row) in rows.iter().enumerate() {
        let h = i / 12;
        assert_eq!(row["date"], format!("2026-11-01 {h:02}:00"));
        assert_eq!(row["user_id"], format!("u{:02}", i % 12 + 1));
        assert_eq!(row["requests"], if h == 1 { 2 } else { 0 });
    }
}

#[tokio::test]
async fn homepage_users_follow_period_role_and_distinct_metrics() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let token = a["access_token"].as_str();
    let read = async |path: &str, args: &str| {
        api(&app, "GET", &format!("{path}?{DAYS}&{args}"), None, token).await
    };
    let trend = format!("{ROOT}/users-trend");
    let rank = format!("{ROOT}/users-ranking");
    for path in [&trend, &rank] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
        assert_eq!(
            api(&app, "GET", path, None, b["access_token"].as_str())
                .await
                .0,
            403
        );
        assert_eq!(read(path, "").await.0, 503);
        assert_eq!(read(path, "scope=bad").await.0, 400);
    }
    assert_eq!(read(&trend, "granularity=week").await.0, 400);
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','p','anthropic','apikey'); INSERT INTO users(id,email,password_hash,role) VALUES('c','c@example.test','fixture','user'); UPDATE users SET username='Ordinary' WHERE id='b'; INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) SELECT id,id,'test','{}','then','then','then' FROM users;").execute(&db).await.unwrap();
    let data = async |p: &str, q: &str| {
        let (s, v) = read(p, q).await;
        assert_eq!(s, 200, "{p}: {v}");
        v["data"].clone()
    };
    assert_eq!(data(&rank, "").await["total_requests"], 0);
    assert_eq!(data(&trend, "").await["trend"], json!([]));
    for (i, (user, ts, tokens, paid)) in [
        ("a", "2026-03-08T04:59:59Z", 300, "4.00000000"),
        ("a", "2026-03-08T05:00:00Z", 30, "0.10000000"),
        ("b", "2026-03-08T07:10:00Z", 8, "0.50000001"),
        ("b", "2026-03-09T04:59:59Z", 2, "0.49999999"),
        ("c", "2026-03-08T05:10:00Z", 15, "1.00000000"),
        ("c", "2026-03-09T05:00:00Z", 200, "2.00000000"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,?,?,'p',randomblob(32),zeroblob(32),1,'sent',100000000,10000,1,0,'UTC','0',1,'settled',unixepoch(?)*1000000,?,0,'1.00000000',?)").bind(i.to_string()).bind(user).bind(user).bind(ts).bind(tokens).bind(paid).execute(&db).await.unwrap();
    }
    let r = data(&rank, "scope=all&limit=1&request_type=invalid").await;
    assert_eq!(r["ranking"].as_array().unwrap().len(), 1);
    assert_eq!(r["ranking"][0]["user_id"], "c");
    assert_eq!(r["ranking"][0]["tokens"], 15);
    assert_eq!(
        (
            r["total_requests"].as_i64(),
            r["total_tokens"].as_i64(),
            r["total_actual_cost"].as_f64()
        ),
        (Some(4), Some(55), Some(2.1))
    );
    // The empty ranking was cached before the fixture inserted usage. A different
    // limit reads the newly populated range without waiting five minutes.
    assert_eq!(data(&rank, "").await["total_tokens"], 0);
    assert_eq!(data(&rank, "limit=11").await["total_tokens"], 25);
    let r = data(
        &trend,
        "scope=all&limit=1&metric=unknown&granularity=hour&user_id=bad",
    )
    .await;
    assert_eq!(r["metric"], "tokens");
    let points = r["trend"].as_array().unwrap();
    // Upstream generates wall-clock buckets, including the DST gap and next local midnight.
    assert_eq!(points.len(), 25);
    assert!(points.iter().all(|p| p["user_id"] == "a"));
    assert_eq!(points[0]["tokens"], 30);
    assert_eq!(points[2]["date"], "2026-03-08 02:00");
    assert_eq!(points[2]["requests"], 0);
    assert_eq!(points[24]["date"], "2026-03-09 00:00");
    let r = data(&trend, "scope=all&limit=1&metric=actual_cost").await;
    assert_eq!(r["metric"], "actual_cost");
    let p = &r["trend"][0];
    assert_eq!(p.as_object().unwrap().len(), 8);
    assert_eq!(p["user_id"], "b"); // tied paid, ID wins (unlike spending ranking).
    assert_eq!(p["username"], "Ordinary");
    assert_eq!(p["email"], "b@example.test");
    assert_eq!(p["actual_cost"].as_f64(), Some(0.50000001));
    assert_eq!(r["trend"][1]["tokens"], 2);
    let flags = "include_stats=false&include_users_trend=true&include_model_stats=false&model=absent&users_trend_limit=1&scope=regular";
    for (path, who) in [
        ("admin/dashboard/snapshot-v2", "c"),
        ("admin/accounts/admin-usage/snapshot", "a"),
    ] {
        let r = data(path, flags).await;
        assert!(r.get("trend").is_none());
        assert_eq!(r["users_trend"].as_array().unwrap().len(), 2);
        assert_eq!(r["users_trend"][0]["user_id"], who);
    }
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(&rank, "scope=all").await.0, 401);
}

#[tokio::test]
async fn dashboard_key_history_counts_deleted_keys_and_rechecks_cached_access() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let user_token = user["access_token"].as_str();
    let deleted = "aaaaaaaa-0000-4000-8000-000000000001";
    let unknown = "bbbbbbbb-0000-4000-8000-000000000002";
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','p','anthropic','apikey');")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES(?,'b','retired','{}','then','then','then')")
        .bind(deleted).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,tariff,responses_write,cached_input,base_cost,actual_cost)
        SELECT stamp,'b',?,'p',randomblob(32),zeroblob(32),1,'gpt-4.1-mini',100000000,10000,1,0,'UTC','0',1,'settled',stamp*1000000,3,1,'responses-mini-v1',2,4,'1.00000000','0.50000000'
        FROM (SELECT unixepoch('2020-12-31T16:00:00Z') AS stamp UNION SELECT unixepoch('2021-01-02T16:00:00Z') UNION SELECT unixepoch()-1 UNION SELECT unixepoch()+86400)")
        .bind(deleted).execute(&db).await.unwrap();
    let trend = "admin/dashboard/api-keys-trend?start_date=2021-01-01&end_date=2021-01-02&timezone=Asia%2FShanghai&granularity=week";
    let batch = "admin/dashboard/api-keys-usage";
    let (s, v) = api(&app, "GET", trend, None, token).await;
    assert_eq!(s, 200);
    assert_eq!(
        v["data"]["trend"],
        json!([{"date":"2020-53","api_key_id":deleted,"key_name":"retired","requests":1,"tokens":10}])
    );
    assert_eq!(
        api(&app, "GET", &format!("{trend}&scope=admin"), None, token)
            .await
            .1["data"]["trend"],
        json!([])
    );
    let mut ids = vec![deleted; 101];
    ids.push(unknown);
    let upper = deleted.to_ascii_uppercase();
    ids.push(&upper);
    let body = json!({"api_key_ids":ids,"days":500});
    let (s, v) = api(&app, "POST", batch, Some(body.clone()), token).await;
    assert_eq!(s, 200);
    let stats = &v["data"]["stats"];
    assert_eq!(stats[deleted]["total_requests"], 1);
    assert_eq!(stats[deleted]["total_tokens"], 10);
    assert_eq!(stats[deleted]["total_actual_cost"].as_f64(), Some(0.5));
    assert_eq!(stats[unknown]["total_requests"], 0);
    assert_eq!(stats[upper]["total_requests"], 0);
    assert_eq!(
        api(&app, "POST", batch, Some(body.clone()), user_token)
            .await
            .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "POST",
            "usage/dashboard/api-keys-usage",
            Some(body),
            user_token
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(
            &app,
            "POST",
            "usage/dashboard/api-keys-usage",
            Some(json!({"api_key_ids":[deleted]})),
            user_token
        )
        .await
        .1["data"]["stats"],
        json!({})
    );
    let (s, created) = api(&app, "POST", "admin/settings/admin-api-keys", Some(json!({"name":"Dashboard reader","enabled":true,"policy":{"global_permissions":["dashboard.read"]}})), token).await;
    assert_eq!(s, 200);
    let key = created["data"]["key"].as_str().unwrap();
    let read = async |path: &str| {
        app.clone()
            .oneshot(
                Request::get(format!("/api/v1/{path}"))
                    .header("x-api-key", key)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    };
    let authorized = read(trend).await;
    assert_eq!(authorized.status(), 200);
    assert_eq!(authorized.headers()["x-snapshot-cache"], "hit");
    assert_eq!(read("admin/dashboard/realtime").await.status(), 200);
    assert_eq!(
        read("admin/accounts/admin-usage/snapshot").await.status(),
        403
    );
    sqlx::query("UPDATE scoped_admin_api_keys SET enabled=0 WHERE name='Dashboard reader'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(trend).await.status(), 401);
}

#[tokio::test]
async fn aggregation_backfill_checks_admin_permission_times_and_disabled_switch() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    let (_dir, app, _db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let token = a["access_token"].as_str();
    let path = "admin/dashboard/aggregation/backfill";
    let range = json!({"start":"2026-03-08T01:05:00-05:00","end":"2026-03-08T04:05:00-04:00"});
    for (who, status) in [(None, 401), (b["access_token"].as_str(), 403)] {
        assert_eq!(
            api(&app, "POST", path, Some(range.clone()), who).await.0,
            status
        );
    }
    for (body, code, message) in [
        (json!({"start":1}), 400, "Invalid request body"),
        (json!({}), 400, "Invalid start time"),
        (
            json!({"start":"2026-01-01T00:00:00Z"}),
            400,
            "Invalid end time",
        ),
        (range.clone(), 403, "Backfill is disabled"),
    ] {
        let (actual, v) = api(&app, "POST", path, Some(body), token).await;
        assert_eq!(actual, code);
        assert_eq!(v["message"], message);
    }
    let (_,created)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"fixture reader","enabled":true,"policy":{"global_permissions":["dashboard.read"]}})),token).await;
    let res = app
        .oneshot(
            Request::post(format!("/api/v1/{path}"))
                .header("x-api-key", created["data"]["key"].as_str().unwrap())
                .header("content-type", "application/json")
                .body(Body::from(range.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 403);
    let body: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 8192).await.unwrap())
            .unwrap();
    assert_ne!(body["message"], "Backfill is disabled");
}
