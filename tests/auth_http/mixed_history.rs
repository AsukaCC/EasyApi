use super::*;

const LIVE: &str = "00000000-0000-7000-8000-000000000001";
const OLD: &str = "00000000-0000-7000-8000-000000000002";

async fn seed(db: &sqlx::SqlitePool) {
    sqlx::query("INSERT INTO users(id,email,role,password_hash,deleted_at) VALUES(?,'mixed@example.test','user','fixture','then'),(?,'mixed@example.test','user','fixture',NULL)")
        .bind(OLD).bind(LIVE).execute(db).await.unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'s',0,'0','0','0');
        INSERT INTO legacy_wallet_history_manifest VALUES(1,'s',2,'3.00000000');
        INSERT INTO legacy_point_manifest VALUES(1,'s',2,2,'3.00000000','0.00000000');")
        .execute(db).await.unwrap();
    for (id, owner, time) in [("c", LIVE, 2), ("a", LIVE, 1)] {
        sqlx::query("INSERT INTO legacy_wallet_history VALUES(?,?,'credit','1.50000000','shared','imported',?)").bind(id).bind(owner).bind(time).execute(db).await.unwrap();
        sqlx::query("INSERT INTO legacy_point_details VALUES(?,'admin_adjustment',1,'1.50000000','0.00000000','0.00000000','1.50000000','0.00000000','0.00000000')").bind(id).execute(db).await.unwrap();
    }
    for (id, owner) in [("b", LIVE), ("d", OLD)] {
        sqlx::query("INSERT INTO admin_wallet_events VALUES(?,?,'actor','adjust','0.00000000','1.00000001','-1.00000001','2.00000000','3.00000001','1.00000001','0.00000000','shared','new',2)")
            .bind(id).bind(owner).execute(db).await.unwrap();
    }
}

async fn page(app: &Router, path: &str, token: &str) -> Value {
    let (s, v) = api(app, "GET", path, None, Some(token)).await;
    assert_eq!(s, 200, "{path}: {v}");
    v["data"].clone()
}

#[tokio::test]
async fn mixed_history_balance_counts_events_once_across_pages() {
    let (_tmp, app, db) = fixture().await;
    seed(&db).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let path = format!("admin/users/{LIVE}/balance-history");
    for (i, id) in ["c", "b", "a"].into_iter().enumerate() {
        let result = page(&app, &format!("{path}?page={}&page_size=1", i + 1), token).await;
        assert_eq!(result["total"], 3);
        assert_eq!(result["pages"], 3);
        assert_eq!(result["items"][0]["id"], id);
        assert_eq!(result["items"][0]["used_by"], LIVE);
        if id == "b" {
            assert_eq!(result["items"][0]["value"].to_string(), "0.00000000");
        }
    }
    assert_eq!(
        page(&app, &format!("{path}?page=4&limit=1"), token).await["items"],
        json!([])
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("admin/users/{OLD}/balance-history"),
            None,
            Some(token)
        )
        .await
        .0,
        404
    );
    sqlx::query("UPDATE legacy_wallet_history_manifest SET source_id='other'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, Some(token)).await.0, 503);
}

#[tokio::test]
async fn mixed_history_points_filters_after_combining_sources_and_splitting_buckets() {
    let (_tmp, app, db) = fixture().await;
    seed(&db).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let path = "admin/users/point-changes";
    let list = page(&app, &format!("{path}?keyword=mixed%40example.test"), token).await;
    assert_eq!(list["total"], 6);
    for (item, id) in list["items"].as_array().unwrap().iter().zip([
        "d:bonus",
        "d:recharge",
        "c:recharge",
        "b:bonus",
        "b:recharge",
        "a:recharge",
    ]) {
        assert_eq!(item["id"], id);
        assert_eq!(
            item["user_id"],
            if id.starts_with('d') { OLD } else { LIVE }
        );
    }
    let only = page(
        &app,
        &format!("{path}?user_id={LIVE}&direction=decrease&point_type=bonus"),
        token,
    )
    .await;
    assert_eq!(only["total"], 1);
    let row = &only["items"][0];
    assert_eq!(row["id"], "b:bonus");
    assert_eq!(row["amount"].to_string(), "-1.00000001");
    assert_eq!(row["balance_before"].to_string(), "3.00000001");
    assert_eq!(row["balance_after"], row["balance_before"]);
    let second = page(
        &app,
        &format!("{path}?user_id={LIVE}&page=2&limit=2"),
        token,
    )
    .await;
    assert_eq!(second["total"], 4);
    assert_eq!(second["items"], json!([list["items"][4], list["items"][5]]));
    sqlx::query("UPDATE legacy_point_manifest SET records=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", path, None, Some(token)).await.0, 503);
}

#[tokio::test]
async fn mixed_history_refuses_reused_transaction_ids_from_either_source() {
    let (_tmp, _app, db) = fixture().await;
    seed(&db).await;
    for stmt in [
        "INSERT INTO legacy_wallet_history SELECT 'b',user_id,action,amount,source_id,notes,created_at_us FROM legacy_wallet_history WHERE id='a'",
        "INSERT INTO admin_wallet_events SELECT 'a',user_id,actor_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,source_id,notes,created_at_us FROM admin_wallet_events WHERE id='b'",
        "UPDATE admin_wallet_events SET id='a' WHERE id='b'",
        "UPDATE legacy_wallet_history SET id='b' WHERE id='a'",
    ] {
        let err = sqlx::query(stmt).execute(&db).await.expect_err(stmt);
        assert!(
            err.to_string().contains("wallet history ID conflict"),
            "{err}"
        );
    }
}

const LOCAL_ACCOUNT: &str = "00000000-0000-7000-8000-000000000010";
const ARCHIVE_ACCOUNT: &str = "00000000-0000-7000-8000-000000000011";

async fn usage_receipts(db: &sqlx::SqlitePool, key: &str) -> i64 {
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'source',1,'2','1','1');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('00000000-0000-7000-8000-000000000010','local','anthropic','apikey');")
        .execute(db).await.unwrap();
    let ts = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,'b',?, '00000000-0000-7000-8000-000000000010',randomblob(32),zeroblob(32),1,'model','model',100000000,10000,0,0,'UTC','0',?,'settled',?,3,4,'0.00000001','0.00000001')")
        .bind(LIVE).bind(key).bind(ts).bind(ts).execute(db).await.unwrap();
    let doc = json!({"id":OLD,"api_key_id":key,"account_id":ARCHIVE_ACCOUNT,"user_id":"b","model":"model","input_tokens":1,"output_tokens":1,"cache_creation_tokens":0,"cache_read_tokens":0,"total_cost":serde_json::from_str::<Value>("0.0000000001").unwrap(),"actual_cost":serde_json::from_str::<Value>("0.0000000001").unwrap()});
    sqlx::query("INSERT INTO legacy_usage_history(id,user_id,key_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,source_account_platform) VALUES(?,'b',?,?,'model',1,0,0,?,'anthropic')")
        .bind(OLD).bind(key).bind(ts).bind(doc.to_string()).execute(db).await.unwrap();
    ts
}

#[tokio::test]
async fn key_list_uses_latest_visible_address_from_both_histories() {
    let (_tmp, app, db) = fixture().await;
    let user = login(&app, "b").await;
    let token = user["access_token"].as_str().unwrap();
    let (key, _) = super::gateway_usage::create(
        &app,
        token,
        json!({"name":"ip history","group_id":super::gateway_usage::GROUP}),
    )
    .await;
    usage_receipts(&db, &key).await;
    let path = "keys?search=ip%20history";
    sqlx::query("UPDATE message_calls SET ip_address='192.0.2.8' WHERE id=?")
        .bind(LIVE)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE legacy_usage_history SET doc=json_set(doc,'$.ip_address','2001:db8::9') WHERE id=?",
    )
    .bind(OLD)
    .execute(&db)
    .await
    .unwrap();
    // Equal timestamps select the larger ID (the imported receipt here).
    assert_eq!(
        page(&app, path, token).await["items"][0]["last_used_ip"],
        "2001:db8::9"
    );
    assert_eq!(
        page(&app, &format!("keys/{key}"), token).await["last_used_ip"],
        Value::Null
    );
    sqlx::query("UPDATE message_calls SET measured_us=measured_us+1 WHERE id=?")
        .bind(LIVE)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        page(&app, path, token).await["items"][0]["last_used_ip"],
        "192.0.2.8"
    );
    assert_eq!(
        page(&app, &format!("usage/{LIVE}"), token).await["ip_address"],
        "192.0.2.8"
    );
    sqlx::query("INSERT INTO native_usage_removed(id) VALUES(?)")
        .bind(LIVE)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        page(&app, path, token).await["items"][0]["last_used_ip"],
        "2001:db8::9"
    );
    sqlx::query("UPDATE legacy_usage_history SET doc=json_set(doc,'$.ip_address','') WHERE id=?")
        .bind(OLD)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        page(&app, path, token).await["items"][0]["last_used_ip"],
        Value::Null
    );
}

#[tokio::test]
async fn personal_usage_pages_and_charts_include_both_ledgers_after_import() {
    let (_tmp, app, db) = fixture().await;
    let user = login(&app, "b").await;
    let other = login(&app, "a").await;
    let token = user["access_token"].as_str().unwrap();
    let (key, secret) = super::gateway_usage::create(
        &app,
        token,
        json!({"name":"shared key","group_id":super::gateway_usage::GROUP}),
    )
    .await;
    usage_receipts(&db, &key).await;
    for (n, id) in [(1, LIVE), (2, OLD)] {
        let list = page(
            &app,
            &format!("usage?api_key_id={key}&sort_by=model&sort_order=asc&page={n}&page_size=1"),
            token,
        )
        .await;
        assert_eq!(list["total"], 2);
        assert_eq!(list["items"][0]["id"], id);
        assert_eq!(list["items"][0]["api_key"]["name"], "shared key");
        let path = format!("usage/{id}");
        assert_eq!(page(&app, &path, token).await["id"], id);
        assert_eq!(
            api(&app, "GET", &path, None, other["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    let stats = page(&app, "usage/stats", token).await;
    assert_eq!(stats["total_tokens"], 9);
    assert_eq!(stats["total_actual_cost"].to_string(), "0.0000000101");
    let snap = page(&app, "usage/dashboard/snapshot-v2", token).await;
    assert_eq!(snap["models"][0]["requests"], 2);
    let model = snap["models"][0]["model"].as_str().unwrap();
    let by_key = format!("usage/dashboard/snapshot-v2?api_key_id={key}&include_group_stats=false");
    let filtered = page(&app, &format!("{by_key}&model={model}"), token).await;
    assert_eq!(filtered["trend"], snap["trend"]);
    assert_eq!(filtered["models"], snap["models"]);
    let missing = page(&app, &format!("{by_key}&model=missing-model"), token).await;
    assert_eq!(missing["trend"], json!([]));
    assert_eq!(missing["models"], json!([]));
    assert_eq!(snap["trend"][0]["actual_cost"], stats["total_actual_cost"]);
    let daily = page(&app, &format!("user/api-keys/{key}/usage/daily"), token).await;
    assert_eq!(daily["items"][0]["actual_cost"], stats["total_actual_cost"]);
    let batch = api(
        &app,
        "POST",
        "usage/dashboard/api-keys-usage",
        Some(json!({"api_key_ids":[key]})),
        Some(token),
    )
    .await;
    assert_eq!(
        batch.1["data"]["stats"][&key]["total_actual_cost"],
        stats["total_actual_cost"]
    );
    let (empty, other_secret) = super::gateway_usage::create(
        &app,
        token,
        json!({"name":"empty key","group_id":super::gateway_usage::GROUP}),
    )
    .await;
    let auth = [("x-api-key", secret.as_str())];
    let query = format!("?api_key_id={empty}&user_id=a&timezone=UTC");
    let (status, history) = super::gateway_usage::get(&app, &query, &auth).await;
    assert_eq!(status, 200);
    assert_eq!(
        history["usage"]["total"]["actual_cost"],
        stats["total_actual_cost"]
    );
    assert_eq!(history["usage"]["total"]["requests"], 2);
    assert_eq!(history["usage"]["tpm"], 1);
    assert_eq!(history["daily_usage"], daily["items"]);
    assert!(history.get("model_stats").is_none());
    sqlx::query("UPDATE legacy_usage_history SET doc=json_set(doc,'$.account_billed_points',json('1234567.00000000000001')) WHERE id=?").bind(OLD).execute(&db).await.unwrap();
    let (_, archived_cost) = super::gateway_usage::get(&app, &query, &auth).await;
    assert_eq!(
        archived_cost["model_stats"][0]["account_cost"].to_string(),
        "1234567.00000001000001"
    );
    sqlx::query("UPDATE legacy_usage_history SET doc=json_remove(doc,'$.account_billed_points'), admin_doc=? WHERE id=?")
        .bind(r#"{"account_rate_multiplier":2}"#)
        .bind(OLD)
        .execute(&db)
        .await
        .unwrap();
    let (_, history) = super::gateway_usage::get(&app, &query, &auth).await;
    let model = &history["model_stats"][0];
    assert_eq!(model["model"], "model");
    assert_eq!(model["requests"], 2);
    assert_eq!(model["account_cost"].to_string(), "0.0000000102");
    let (_, past) = super::gateway_usage::get(&app, "?end_date=2000-01-01", &auth).await;
    assert!(past.get("model_stats").is_none());
    assert_eq!(past["usage"], history["usage"]);
    let (_, isolated) = super::gateway_usage::get(
        &app,
        &format!("?api_key_id={key}"),
        &[("x-api-key", other_secret.as_str())],
    )
    .await;
    assert_eq!(isolated["usage"]["total"]["requests"], 0);
    assert_eq!(isolated["daily_usage"], json!([]));
    assert!(isolated.get("model_stats").is_none());
    let dashboard = page(&app, "usage/dashboard/stats", token).await;
    assert_eq!(dashboard["by_platform"][0]["total_requests"], 2);
    assert!(
        sqlx::query("UPDATE legacy_usage_history SET id=? WHERE id=?")
            .bind(LIVE)
            .bind(OLD)
            .execute(&db)
            .await
            .is_err()
    );
    sqlx::query("INSERT INTO native_usage_removed VALUES(?)")
        .bind(LIVE)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(page(&app, "usage", token).await["total"], 1);
    assert_eq!(
        api(&app, "GET", &format!("usage/{LIVE}"), None, Some(token))
            .await
            .0,
        404
    );
    sqlx::query("DELETE FROM legacy_usage_manifest")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", "usage", None, Some(token)).await.1["reason"],
        "USAGE_HISTORY_INCOMPLETE"
    );
}

#[tokio::test]
async fn admin_reports_and_cleanup_follow_the_same_bound_account_across_cutover() {
    const KEY: &str = "00000000-0000-7000-8000-000000000021";
    let (dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at,status) VALUES(?,'b','shared key',randomblob(32),zeroblob(64),'{}','then','then','active')")
        .bind(KEY).execute(&db).await.unwrap();
    let at = usage_receipts(&db, KEY).await;
    let date = chrono::DateTime::from_timestamp_micros(at)
        .unwrap()
        .date_naive()
        .to_string();
    sqlx::raw_sql(
        "INSERT INTO legacy_admin_usage_manifest VALUES(1,'source',1);
        UPDATE legacy_usage_history SET admin_doc='{}';
        INSERT INTO legacy_usage_cleanup_manifest VALUES(1,'source',0,0);
        INSERT INTO legacy_group_rollup_state(singleton,source_id) VALUES(1,'source');",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO account_import_origins VALUES('source',?,?,zeroblob(32),'{}')")
        .bind(ARCHIVE_ACCOUNT)
        .bind(LOCAL_ACCOUNT)
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    for account in [LOCAL_ACCOUNT, ARCHIVE_ACCOUNT] {
        for (n, id) in [(1, LIVE), (2, OLD)] {
            let list = page(
                &app,
                &format!("admin/usage?account_id={account}&page={n}&page_size=1&sort_order=asc"),
                token,
            )
            .await;
            assert_eq!(list["total"], 2);
            assert_eq!(list["items"][0]["id"], id);
        }
    }
    let stats = page(&app, "admin/usage/stats", token).await;
    assert_eq!(stats["total_actual_cost"].to_string(), "0.0000000101");
    let ranking = page(&app, "admin/dashboard/users-ranking", token).await;
    assert_eq!(ranking["ranking"].as_array().unwrap().len(), 1);
    assert_eq!(ranking["ranking"][0]["requests"], 2);
    assert_eq!(ranking["total_tokens"], 9);
    let breakdown = page(&app, "admin/dashboard/user-breakdown?model=model", token).await;
    assert_eq!(breakdown["users"][0]["requests"], 2);

    // This historical account happens to have the local UUID of the selected account.
    // It has a different origin and must survive the cleanup.
    sqlx::query("INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc)
        SELECT 'unrelated',user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,json_set(doc,'$.id','unrelated','$.account_id',?),admin_doc
        FROM legacy_usage_history WHERE id=?").bind(LOCAL_ACCOUNT).bind(OLD).execute(&db).await.unwrap();
    sqlx::raw_sql("UPDATE legacy_usage_manifest SET records=2; UPDATE legacy_admin_usage_manifest SET records=2;").execute(&db).await.unwrap();
    let request = Request::post("/api/v1/admin/usage/cleanup-tasks")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("idempotency-key", "mixed-account-cleanup")
        .body(Body::from(
            json!({"start_date":date,"end_date":date,"timezone":"UTC","account_id":LOCAL_ACCOUNT})
                .to_string(),
        ))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    let data: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    let task = data["data"]["id"].as_str().unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let worker = tokio::spawn(async move { store.run_usage_cleanup(chrono_tz::UTC).await });
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let (status, count): (String, i64) =
                sqlx::query_as("SELECT status,deleted_rows FROM usage_cleanup_tasks WHERE id=?")
                    .bind(task)
                    .fetch_one(&db)
                    .await
                    .unwrap();
            if status == "succeeded" {
                assert_eq!(count, 2);
                break;
            }
            assert_ne!(status, "failed");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT id FROM usage_report_rows")
            .fetch_all(&db)
            .await
            .unwrap(),
        ["unrelated"]
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT id FROM message_calls WHERE state='settled'")
            .fetch_all(&db)
            .await
            .unwrap(),
        [LIVE]
    );
}
