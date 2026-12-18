use super::{api, fixture, login};
use serde_json::json;

const PATH: &str = "admin/dashboard/account-quotas";

#[tokio::test]
async fn realtime_capacity_is_instance_scoped_and_rechecks_admin_session() {
    let (_dir, app, db) = fixture().await;
    let path = "admin/dashboard/realtime";
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, body) = api(&app, "GET", path, None, a["access_token"].as_str()).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"],
        json!({"active_requests":0,"requests_per_minute":0,"average_response_time":0,"error_rate":0,"ws_pool_connections":0,"ws_pool_max_connections":512})
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, a["access_token"].as_str())
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn weekly_quota_uses_observed_windows_and_active_group_memberships() {
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    for url in [PATH.to_string(), format!("{PATH}/accounts")] {
        assert_eq!(api(&app, "GET", &url, None, None).await.0, 401);
        assert_eq!(
            api(&app, "GET", &url, None, b["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    let get = async |suffix: &str| {
        let (s, v) = api(&app, "GET", &format!("{PATH}{suffix}"), None, admin).await;
        assert_eq!(s, 200, "{v}");
        assert!(!v.to_string().contains("synthetic-secret"));
        v["data"].clone()
    };
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','a','k','{}','then','then','then');").execute(&db).await.unwrap();
    sqlx::query("UPDATE groups SET status='inactive'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get("").await["platforms"], json!([]));
    sqlx::raw_sql("INSERT INTO groups(id,name,platform,sort_order) VALUES('g','one','anthropic',1),('h','two','anthropic',0),('e','empty','openai',3),('i','inactive','grok',4); UPDATE groups SET status='inactive' WHERE id='i';").execute(&db).await.unwrap();
    let ts: i64 = sqlx::query_scalar("SELECT unixepoch()-600")
        .fetch_one(&db)
        .await
        .unwrap();
    let acct = |name: &str, extra| json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":format!("synthetic-secret-{name}")},"extra":extra});
    let rows = json!([
        acct(
            "z",
            json!({"passive_weekly_quota":{"used_percent":50,"reset_at":ts+86400,"observed_at":ts,"source":"synthetic-secret"},"model_rate_limits":{"claude-fable-5":{"rate_limit_reset_at":ts+2000},"synthetic-secret":{"rate_limit_reset_at":ts+2001}}})
        ),
        acct(
            "Alpha",
            json!({"passive_weekly_quota":{"used_percent":90,"reset_at":ts-1},"codex_7d_used_percent":"25","codex_usage_updated_at":ts-86400})
        ),
        acct(
            "Zero",
            json!({"passive_usage_7d_utilization":0,"passive_usage_sampled_at":ts})
        ),
        acct(
            "NoCost",
            json!({"grok_billing_snapshot":{"usage_percent":10,"updated_at":ts}})
        ),
        acct("ignore", json!({}))
    ]);
    let (_, v) = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":rows,"proxies":[]}})),
        admin,
    )
    .await;
    assert_eq!(v["data"]["account_created"], 5, "{v}");
    let saved: Vec<(String, String)> = sqlx::query_as(
        "SELECT account_id,quota_projection FROM upstream_account_data ORDER BY account_id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(!format!("{saved:?}").contains("synthetic-secret"));
    sqlx::query("UPDATE upstream_account_data SET quota_projection=NULL")
        .execute(&db)
        .await
        .unwrap();
    drop(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    assert_eq!(
        sqlx::query_as::<_, (String, String)>(
            "SELECT account_id,quota_projection FROM upstream_account_data ORDER BY account_id"
        )
        .fetch_all(&db)
        .await
        .unwrap(),
        saved
    );
    sqlx::raw_sql("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,'g' FROM upstream_accounts WHERE name<>'ignore'; INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,'h' FROM upstream_accounts WHERE name='z'; INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,'i' FROM upstream_accounts WHERE name='ignore'; UPDATE upstream_account_data SET rate_limit_reset_at=unixepoch()+100, fable_limit_until=unixepoch()+500 WHERE account_id IN (SELECT id FROM upstream_accounts WHERE name IN ('z','Zero')); UPDATE upstream_account_data SET overload_until=unixepoch()+100 WHERE account_id IN (SELECT id FROM upstream_accounts WHERE name='Alpha'); UPDATE upstream_account_data SET envelope=zeroblob(64);").execute(&db).await.unwrap();
    for (i, (name, us)) in [
        ("z", (ts - 6 * 86400) * 1_000_000),
        ("z", (ts - 6 * 86400) * 1_000_000 - 1),
        ("z", ts * 1_000_000),
        ("z", ts * 1_000_000 + 1),
        ("Alpha", (ts - 86400) * 1_000_000),
        ("Alpha", ts * 1_000_000),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) SELECT ?,'a','k',id,randomblob(32),zeroblob(32),1,'m',100000000,5000,1,0,'UTC','0',1,'settled',?,1,0,'4.00000000','0.01000000' FROM upstream_accounts WHERE name=?").bind(i.to_string()).bind(us).bind(name).execute(&db).await.unwrap();
    }
    let result = get("").await;
    let p = &result["platforms"][0];
    let s = &p["summary"];
    assert_eq!(p["platform"], "anthropic");
    assert_eq!(p["groups"][0]["id"], "h");
    assert_eq!(p["groups"][1]["id"], "g");
    assert_eq!(p["groups"][0]["summary"]["coverage_complete"], true);
    for (k, n) in [
        ("enabled_account_count", 4),
        ("unknown_account_count", 2),
        ("rate_limited_count", 2),
        ("used_points", 6),
        ("estimated_total_points", 16),
        ("available_points", 6),
        ("rate_limited_points", 4),
    ] {
        assert_eq!(s[k].as_f64(), Some(n as f64), "{k}: {s}");
    }
    assert_eq!(s["coverage_complete"], false);
    assert_eq!(s["used_percent"].as_f64(), Some(37.5));
    assert_eq!(
        result["platforms"][1]["groups"][0]["summary"]["enabled_account_count"],
        0
    );
    let list = get("/accounts?group_id=g&platform=anthropic&offset=-3&limit=1000").await;
    assert_eq!(list["limit"], 50);
    assert_eq!(list["offset"], 0);
    assert_eq!(list["total"], 4);
    let r = &list["accounts"];
    assert_eq!(r[0]["name"], "Alpha");
    assert_eq!(r[0]["platform"], "openai");
    assert_eq!(r[0]["weekly"]["source"], "openai_passive");
    assert_eq!(r[0]["state"], "temporarily_unavailable");
    assert_eq!(r[1]["name"], "NoCost");
    assert_eq!(r[1]["weekly"]["known"], false);
    assert!(r[1]["weekly"]["window_start"].is_string());
    assert_eq!(r[2]["model_rate_limit_count"], 2);
    assert_eq!(r[2]["state"], "rate_limited");
    assert_eq!(r[3]["state"], "unknown");
    assert!(r[3]["weekly"].get("window_start").is_none());
    let over = get("/accounts?group_id=g&offset=200").await;
    assert_eq!(over["accounts"], json!([]));
    assert_eq!(over["total"], 4);
    for path in [
        "/accounts?group_id=g&platform=openai",
        "/accounts?group_id=i",
        "/accounts",
    ] {
        assert_eq!(get(path).await["total"], 0);
    }
    // Old and new receipts use different UUIDs for the same bound account.
    sqlx::raw_sql("UPDATE installation SET native_dispatch=0; INSERT INTO legacy_usage_manifest VALUES(1,'fixture',1,1,1,'0','0','0'); INSERT INTO legacy_admin_usage_manifest VALUES(1,'fixture',1); INSERT INTO account_import_origins SELECT 'fixture','00000000-0000-4000-a000-000000000001',id,zeroblob(32),'{}' FROM upstream_accounts WHERE name='z';").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc) SELECT 'old','a',?,'m',1,0,0,json_object('account_id','00000000-0000-4000-a000-000000000001','total_cost',1,'actual_cost',0,'input_tokens',0,'output_tokens',1,'cache_creation_tokens',0,'cache_read_tokens',0),'{\"account_stats_cost\":0.1234567891,\"account_rate_multiplier\":2}' FROM upstream_accounts WHERE name='z'").bind(ts*1_000_000).execute(&db).await.unwrap();
    let archive = get("/accounts?group_id=h").await;
    assert_eq!(
        archive["accounts"][0]["weekly"]["used_points"].as_f64(),
        Some(4.2469135782)
    );
    sqlx::query("UPDATE legacy_admin_usage_manifest SET source_id='different'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", PATH, None, admin).await.0, 503);
    sqlx::query("UPDATE upstream_account_data SET quota_projection=NULL")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get("/accounts?group_id=e").await["total"], 0);
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{PATH}/accounts?group_id=h"),
            None,
            admin
        )
        .await
        .0,
        503
    );
}
