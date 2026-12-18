use super::{api, fixture, login};

#[tokio::test]
async fn history_and_repeat_cancel_preserve_audit_and_progress() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let path = "admin/usage/cleanup-tasks";
    let id = "00000000-0000-4000-8000-000000000001";
    let filters = r#"{"start_time":"2026-01-01T00:00:00Z","end_time":"2026-01-01T23:59:59.999999999Z","request_type":3}"#;
    sqlx::query("INSERT INTO usage_cleanup_tasks(id,status,filters,created_by,deleted_rows,created_us,updated_us) VALUES(?,'running',?,'a',17,100,101)")
        .bind(id).bind(filters).execute(&db).await.unwrap();
    let cancel = format!("{path}/{id}/cancel");
    for (method, url) in [("GET", path), ("POST", &cancel)] {
        assert_eq!(
            api(&app, method, url, None, user["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    let read = async || {
        let (code, json) = api(&app, "GET", path, None, token).await;
        assert_eq!(code, 200);
        assert_eq!(json["data"]["total"], 1);
        json["data"]["items"][0].clone()
    };
    let before = read().await;
    assert_eq!(before["filters"]["request_type"], "ws_v2");
    assert!(before.get("canceled_at").is_none());
    assert_eq!(api(&app, "POST", &cancel, None, token).await.0, 200);
    let after = read().await;
    assert_eq!(after["status"], "canceled");
    assert_eq!(after["canceled_by"], "a");
    assert_eq!(after["deleted_rows"], 17);
    assert_eq!(after["updated_at"], after["canceled_at"]);
    assert_eq!(after["finished_at"], after["canceled_at"]);
    assert_eq!(api(&app, "POST", &cancel, None, token).await.0, 200);
    assert_eq!(read().await, after);
    sqlx::query("UPDATE usage_cleanup_tasks SET status='succeeded' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", &cancel, None, token).await.1["reason"],
        "USAGE_CLEANUP_CANCEL_CONFLICT"
    );
}

#[tokio::test]
async fn created_task_cleans_only_matching_usage_and_preserves_the_receipt() {
    use super::{Body, Request, ServiceExt, Value, to_bytes};
    use serde_json::json;
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acc','acc','anthropic','apikey');
        INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at,status) VALUES('k','b','k',randomblob(32),zeroblob(64),'{}','then','then','active');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost)
        SELECT model,'b','k','acc',randomblob(32),zeroblob(32),1,model,model,100000000,10000,1,0,'UTC','0',1,'settled',unixepoch('2026-01-01')*1000000,1,1,'0.00000001','0.00000001' FROM (SELECT 'm' model UNION ALL SELECT 'other');
        INSERT INTO usage_cost_events SELECT id,user_id,measured_us,actual_cost FROM message_calls;").execute(&db).await.unwrap();
    let post = async |body: Value| {
        let req = Request::post("/api/v1/admin/usage/cleanup-tasks")
            .header(
                "authorization",
                format!("Bearer {}", a["access_token"].as_str().unwrap()),
            )
            .header("content-type", "application/json")
            .header("idempotency-key", "synthetic-usage-cleanup")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let replay = res.headers().contains_key("x-idempotency-replayed");
        let data: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        (status, replay, data)
    };
    let body = json!({"start_date":"2026-01-01","end_date":"2026-01-01","timezone":"UTC","model":" m ","request_type":"sync","stream":true});
    let (status, replayed, first) = post(body.clone()).await;
    assert_eq!(status, 200);
    assert!(!replayed);
    let task = &first["data"];
    assert_eq!(task["status"], "pending");
    assert_eq!(
        task["filters"]["end_time"],
        "2026-01-01T23:59:59.999999999Z"
    );
    assert!(task["filters"].get("stream").is_none());
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let worker = tokio::spawn(async move { store.run_usage_cleanup(chrono_tz::UTC).await });
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let row: (String, i64) =
                sqlx::query_as("SELECT status,deleted_rows FROM usage_cleanup_tasks WHERE id=?")
                    .bind(task["id"].as_str().unwrap())
                    .fetch_one(&db)
                    .await
                    .unwrap();
            if row.0 == "succeeded" {
                assert_eq!(row.1, 1);
                break;
            }
            assert_ne!(row.0, "failed");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    let (status, replay, again) = post(body.clone()).await;
    assert_eq!(status, 200);
    assert!(replay);
    assert_eq!(&again["data"], task);
    let mut different = body;
    different["model"] = json!("other");
    assert_eq!(
        post(different).await.2["reason"],
        "IDEMPOTENCY_KEY_CONFLICT"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM usage_cleanup_tasks")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );

    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT id FROM visible_native_usage_history")
            .fetch_all(&db)
            .await
            .unwrap(),
        ["other"]
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT id FROM usage_cost_events")
            .fetch_all(&db)
            .await
            .unwrap(),
        ["other"]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls WHERE state='settled'")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn dashboard_retention_resumes_at_cutoff_and_keeps_published_totals() {
    let (dir, _app, db) = fixture().await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acc','acc','anthropic','apikey');
        INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at,status) VALUES('k','b','k',randomblob(32),zeroblob(64),'{}','then','then','active');
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost)
        SELECT name,'b','k','acc',randomblob(32),zeroblob(32),1,'m','m',100000000,10000,1,0,'UTC','0',1,'settled',unixepoch('now','-40 days','start of day')*1000000+delta,1,1,'0.00000001','0.00000001'
        FROM (SELECT 'late' name,-2 delta UNION ALL SELECT 'next',-1 UNION ALL SELECT 'boundary',0);
        INSERT INTO usage_cost_events SELECT id,user_id,measured_us,actual_cost FROM message_calls;
        INSERT INTO dashboard_rollups VALUES('UTC/native','day',unixepoch('now','-41 days','start of day')*1000000,unixepoch('now','-41 days','start of day')*1000000,0,2,2,2,0,0,0,'200','200','0',1);
        INSERT INTO dashboard_usage_retention SELECT 'UTC/native',measured_us,measured_us-2,'previous' FROM message_calls WHERE id='boundary';
        INSERT INTO usage_billing_backfill VALUES(1,'');
        INSERT INTO dashboard_billing_retention SELECT 'UTC/native',measured_us FROM message_calls WHERE id='boundary';
        INSERT INTO dashboard_watermarks SELECT 'UTC/native',unixepoch()*1000000,unixepoch()*1000000;")
        .execute(&db).await.unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    easyapi::recover_message_charges(&store).await.unwrap();
    let worker = tokio::spawn(async move { store.run_dashboard_aggregation(chrono_tz::UTC).await });
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM dashboard_usage_retention) OR EXISTS(SELECT 1 FROM dashboard_billing_retention)",
        )
        .fetch_one(&db)
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    let _ = worker.await;
    let tiers:Vec<(String,bool,bool)>=sqlx::query_as("SELECT receipt_id,live_us IS NOT NULL,archived_us IS NOT NULL AND archive_created_us IS NOT NULL FROM usage_billing_keys ORDER BY receipt_id")
        .fetch_all(&db).await.unwrap();
    assert_eq!(
        tiers,
        [
            ("boundary".into(), true, false),
            ("late".into(), false, true),
            ("next".into(), false, true)
        ]
    );
    for query in [
        "SELECT id FROM visible_native_usage_history",
        "SELECT id FROM usage_cost_events",
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, String>(query)
                .fetch_all(&db)
                .await
                .unwrap(),
            ["boundary"]
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls WHERE state='settled'")
            .fetch_one(&db)
            .await
            .unwrap(),
        3
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT paid_e10 FROM dashboard_rollups WHERE requests=2 AND period='day'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        "200"
    );
}
