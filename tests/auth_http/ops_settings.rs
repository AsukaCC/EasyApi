use super::*;
const ADVANCED: &str = "admin/ops/advanced-settings";
const ALERT: &str = "admin/ops/runtime/alert";
const EMAIL: &str = "admin/ops/email-notification/config";
const METRICS: &str = "admin/ops/settings/metric-thresholds";

#[tokio::test]
async fn ops_dialog_round_trips_all_four_sections_without_a_panel_switch() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let get = async |path: &str| api(&app, "GET", path, None, jwt).await;
    let put = async |path: &str, data: Value| api(&app, "PUT", path, Some(data), jwt).await;
    for path in [ADVANCED, ALERT, EMAIL, METRICS] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
        assert_eq!(
            api(
                &app,
                "PUT",
                path,
                Some(json!({})),
                user["access_token"].as_str()
            )
            .await
            .0,
            403
        );
    }
    let ((_, a), (_, r), (_, e), (_, m)) =
        tokio::join!(get(ADVANCED), get(ALERT), get(EMAIL), get(METRICS));
    assert_eq!(a["data"]["data_retention"]["cleanup_schedule"], "0 2 * * *");
    assert_eq!(r["data"]["distributed_lock"]["ttl_seconds"], 30);
    assert_eq!(e["data"]["report"]["error_digest_min_count"], 10);
    assert_eq!(m["data"]["sla_percent_min"], 99.5);
    let mut a = a["data"].clone();
    a["data_retention"]["error_log_retention_days"] = json!(0);
    a["ignore_invalid_api_key_errors"] = json!(false);
    a["openai_account_quota_auto_pause"] =
        json!({"default_threshold_5h":2,"default_threshold_7d":0.85});
    let mut r = r["data"].clone();
    r["evaluation_interval_seconds"] = json!(120);
    let e = json!({"alert":{"enabled":true,"recipients":["fixture@example.test"],"min_severity":" info "}});
    let (a, r, e, m) = tokio::join!(
        put(ADVANCED, a),
        put(ALERT, r),
        put(EMAIL, e),
        put(METRICS, json!({"sla_percent_min":0,"ttft_p99_ms_max":null}))
    );
    assert_eq!([a.0, r.0, e.0, m.0], [200; 4]);
    assert_eq!(
        a.1["data"]["openai_account_quota_auto_pause"]["default_threshold_5h"],
        1.0
    );
    assert_eq!(a.1["data"]["ignore_invalid_api_key_errors"], true);
    assert_eq!(
        get(ADVANCED).await.1["data"]["data_retention"]["error_log_retention_days"],
        0
    );
    assert_eq!(r.1["data"]["evaluation_interval_seconds"], 120);
    assert_eq!(e.1["data"]["report"]["error_digest_min_count"], 10);
    let (_, e) = put(EMAIL, json!({"alert":{"recipients":null}})).await;
    assert_eq!(
        e["data"]["alert"]["recipients"],
        json!(["fixture@example.test"])
    );
    assert_eq!(e["data"]["alert"]["enabled"], false);
    assert_eq!(m.1["data"], json!({"sla_percent_min":0.0}));
    for (path, invalid) in [
        (ADVANCED, json!({"auto_refresh_interval_seconds":14})),
        (
            ALERT,
            json!({"evaluation_interval_seconds":1,"distributed_lock":{"enabled":true}}),
        ),
        (EMAIL, json!({"report":{"error_digest_min_count":-1}})),
        (METRICS, json!({"sla_percent_min":101})),
    ] {
        let before = get(path).await.1;
        assert_eq!(put(path, invalid).await.0, 400);
        assert_eq!(get(path).await.1, before);
    }
    assert_eq!(
        put("admin/settings", json!({"ops_monitoring_enabled":false}))
            .await
            .0,
        200
    );
    for path in [ADVANCED, ALERT, EMAIL, METRICS] {
        assert_eq!(get(path).await.0, 200);
    }
    sqlx::query(
        "INSERT OR REPLACE INTO ops_settings(name,value) VALUES('ops_monitoring_enabled','false')",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(get(ADVANCED).await.0, 200);
}

#[tokio::test]
async fn ops_uses_one_threshold_document_even_for_legacy_alert_clients() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let get = async |path: &str| api(&app, "GET", path, None, jwt).await.1["data"].clone();
    let put = async |path: &str, data: Value| api(&app, "PUT", path, Some(data), jwt).await;
    let mut legacy = get(ALERT).await;
    assert_eq!(legacy["thresholds"], get(METRICS).await);
    legacy["thresholds"] = json!({"sla_percent_min":91});
    sqlx::query("UPDATE ops_settings SET value=? WHERE name='ops_alert_runtime_settings'")
        .bind(legacy.to_string())
        .execute(&db)
        .await
        .unwrap();
    let (status, saved) = put(METRICS, json!({"sla_percent_min":98.5,"ttft_p99_ms_max":0})).await;
    assert_eq!(status, 200);
    assert_eq!(get(ALERT).await["thresholds"], saved["data"]);
    legacy["evaluation_interval_seconds"] = json!(87);
    let (status, updated) = put(ALERT, legacy).await;
    assert_eq!(status, 200);
    assert_eq!(updated["data"]["evaluation_interval_seconds"], 87);
    assert_eq!(updated["data"]["thresholds"], saved["data"]);
    assert_eq!(get(METRICS).await, saved["data"]);
    let raw: String = sqlx::query_scalar(
        "SELECT value FROM ops_settings WHERE name='ops_alert_runtime_settings'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(
        serde_json::from_str::<Value>(&raw)
            .unwrap()
            .get("thresholds")
            .is_none()
    );
}

#[tokio::test]
async fn ops_scoped_updates_keep_quota_and_traffic_edits_independent() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let get = async || api(&app, "GET", ADVANCED, None, jwt).await.1["data"].clone();
    let save = async |data: Value| api(&app, "PUT", ADVANCED, Some(data), jwt).await.0;
    let before = get().await;
    let quota = json!({"default_threshold_5h":0.8,"default_threshold_7d":0.75});
    let change = json!({
        "expected":{"openai_account_quota_auto_pause":{"default_threshold_5h":0,"default_threshold_7d":0}},
        "changes":{"openai_account_quota_auto_pause":quota},
    });
    assert_eq!(save(change.clone()).await, 200);
    let refresh = json!({
        "expected":{"auto_refresh_enabled":before["auto_refresh_enabled"]},
        "changes":{"auto_refresh_enabled":true},
    });
    assert_eq!(save(refresh.clone()).await, 200);
    let now = get().await;
    assert_eq!(now["auto_refresh_enabled"], true);
    assert_eq!(now["data_retention"], before["data_retention"]);
    assert_eq!(now["openai_account_quota_auto_pause"], quota);
    assert_eq!(save(change).await, 409);
    assert_eq!(save(refresh).await, 409);
    let mut invalid_retention = now["data_retention"].clone();
    invalid_retention["cleanup_enabled"] = json!(true);
    invalid_retention["cleanup_schedule"] = json!("60 2 * * *");
    for bad in [
        json!({"expected":{"data_retention":now["data_retention"]},"changes":{"data_retention":invalid_retention}}),
        json!({"expected":{},"changes":{}}),
        json!({"expected":{},"changes":{"auto_refresh_enabled":false}}),
        json!({"expected":{"auto_refresh_enabled":true},"changes":{"auto_refresh_enabled":null}}),
        json!({"expected":{"data_retention":now["data_retention"]},"changes":{"data_retention":{}}}),
        json!({"expected":{"auto_refresh_interval_seconds":30},"changes":{"auto_refresh_interval_seconds":5}}),
        json!({"expected":{"openai_account_quota_auto_pause":quota},"changes":{"openai_account_quota_auto_pause":{"default_threshold_5h":2,"default_threshold_7d":0}}}),
    ] {
        assert_eq!(save(bad).await, 400);
    }
    assert_eq!(get().await, now);
}

#[tokio::test]
async fn ops_preferences_only_write_visible_fields_and_compare_each_change() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let get = async |path: &str| api(&app, "GET", path, None, jwt).await.1["data"].clone();
    let save = async |path: &str, data: Value| api(&app, "PUT", path, Some(data), jwt).await.0;
    let runtime = get(ALERT).await;
    let interval = json!({
        "expected":{"evaluation_interval_seconds":60},
        "changes":{"evaluation_interval_seconds":77}
    });
    let (a, b) = tokio::join!(save(ALERT, interval.clone()), save(ALERT, interval));
    assert!(matches!((a, b), (200, 409) | (409, 200)));
    let updated = get(ALERT).await;
    assert_eq!(runtime["distributed_lock"], updated["distributed_lock"]);
    assert_eq!(runtime["silencing"], updated["silencing"]);
    let mut silence = runtime["silencing"].clone();
    silence["enabled"] = json!(true);
    silence["global_until_rfc3339"] = json!("2030-01-01T00:00:00Z");
    assert_eq!(
        save(
            ALERT,
            json!({"expected":{"silencing":runtime["silencing"]},"changes":{"silencing":silence}})
        )
        .await,
        200
    );
    assert_eq!(get(ALERT).await["evaluation_interval_seconds"], 77);
    let email = json!({"alert":{"enabled":true,"batching_window_seconds":300,"include_resolved_alerts":true},"report":{"enabled":true,"error_digest_min_count":20}});
    assert_eq!(save(EMAIL, email).await, 200);
    let old = get(EMAIL).await;
    let recipients =
        json!({"expected":{"recipients":[]},"changes":{"recipients":["fixture@example.test"]}});
    assert_eq!(save(EMAIL, recipients.clone()).await, 200);
    assert_eq!(save(EMAIL, recipients).await, 409);
    let mail = get(EMAIL).await;
    assert_eq!(mail["report"], old["report"]);
    assert_eq!(mail["alert"]["batching_window_seconds"], 300);
    assert_eq!(mail["alert"]["include_resolved_alerts"], true);
    assert_eq!(mail["alert"]["recipients"], json!(["fixture@example.test"]));
    let threshold = json!({"expected":{"ttft_p99_ms_max":500},"changes":{"ttft_p99_ms_max":null}});
    assert_eq!(save(METRICS, threshold.clone()).await, 200);
    assert_eq!(save(METRICS, threshold).await, 409);
    assert!(get(METRICS).await.get("ttft_p99_ms_max").is_none());
    assert_eq!(
        save(
            METRICS,
            json!({"expected":{"ttft_p99_ms_max":null},"changes":{"ttft_p99_ms_max":125}})
        )
        .await,
        200
    );
    assert_eq!(get(ALERT).await["thresholds"]["ttft_p99_ms_max"], 125.0);
    assert_eq!(get(METRICS).await["sla_percent_min"], 99.5);
    for (path, key) in [
        (ALERT, "thresholds"),
        (ALERT, "distributed_lock"),
        (EMAIL, "report"),
        (EMAIL, "batching_window_seconds"),
        (METRICS, "unknown"),
    ] {
        let before = get(path).await;
        assert_eq!(
            save(
                path,
                json!({"expected":{(key):null},"changes":{(key):true}})
            )
            .await,
            400
        );
        assert_eq!(get(path).await, before);
    }
}

#[tokio::test]
async fn ops_settings_require_full_access_for_machine_credentials() {
    let (_dir, app, _db) = fixture().await;
    let session = login(&app, "a").await;
    for (policy, expected) in [
        (json!({"global_permissions":["ops.read"]}), 403),
        (json!({"full_access":true}), 200),
    ] {
        let (s,created)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"ops fixture","enabled":true,"policy":policy,"confirm_full_access":true})),session["access_token"].as_str()).await;
        assert_eq!(s, 200);
        for method in ["GET", "PUT"] {
            let body = if method == "PUT" {
                Body::from(r#"{"sla_percent_min":95}"#)
            } else {
                Body::empty()
            };
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{METRICS}"))
                .header("x-api-key", created["data"]["key"].as_str().unwrap())
                .header("content-type", "application/json")
                .body(body)
                .unwrap();
            assert_eq!(
                app.clone().oneshot(req).await.unwrap().status().as_u16(),
                expected
            );
        }
    }
}

#[tokio::test]
async fn ops_settings_page_normalizes_query_mode_and_collection_interval() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings";
    let (_, v) = api(&app, "GET", path, None, jwt).await;
    assert_eq!(v["data"]["ops_query_mode_default"], "auto");
    assert_eq!(v["data"]["ops_metrics_interval_seconds"], 60);
    for (mode, raw, expected, seconds) in [
        (" RAW ", 1, "raw", 60),
        ("PreAgg", 100, "preagg", 100),
        ("unknown", 4000, "auto", 3600),
    ] {
        let (s,v)=api(&app,"PUT",path,Some(json!({"ops_query_mode_default":mode,"ops_realtime_monitoring_enabled":false,"ops_metrics_interval_seconds":raw})),jwt).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"]["ops_query_mode_default"], expected);
        assert_eq!(v["data"]["ops_realtime_monitoring_enabled"], false);
        assert_eq!(v["data"]["ops_metrics_interval_seconds"], seconds);
    }
    sqlx::query(
        "UPDATE ops_settings SET value='not-an-integer' WHERE name='ops_metrics_interval_seconds'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"]["ops_metrics_interval_seconds"],
        60
    );
}

#[tokio::test]
async fn ops_system_log_filters_match_cleanup_and_record_the_operator() -> anyhow::Result<()> {
    let (dir, _, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await?;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite")).await?;
    let (stop, worker) = store.start_system_logs()?;
    store.log_warning("fixture.monitor", "Fixture service deferred");
    store.log_warning("fixture.unrelated", "Fixture service ready");
    stop.send(()).unwrap();
    worker.await?;
    let app = easyapi::router(store);
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let admin = admin["access_token"].as_str();
    let health = "admin/ops/system-logs/health";
    assert_eq!(
        api(&app, "GET", health, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (_, metrics) = api(&app, "GET", health, None, admin).await;
    assert_eq!(metrics["data"]["written_count"], 2);
    let path = "admin/ops/system-logs?level=WARN&q=serv_ce%20Defer%25";
    let (code, data) = api(&app, "GET", path, None, admin).await;
    assert_eq!(code, 200);
    assert_eq!(data["data"]["total"], 1);
    assert_eq!(data["data"]["items"][0]["component"], "fixture.monitor");
    let cleanup = "admin/ops/system-logs/cleanup";
    assert_eq!(
        api(&app, "POST", cleanup, Some(json!({})), admin).await.1["reason"],
        "OPS_SYSTEM_LOG_CLEANUP_FILTER_REQUIRED"
    );
    let result = api(
        &app,
        "POST",
        cleanup,
        Some(json!({"level":"WARN","q":"serv_ce Defer%"})),
        admin,
    )
    .await;
    assert_eq!(result.1["data"]["deleted"], 1);
    let audit:(String,i64,String)=sqlx::query_as("SELECT operator_id,deleted_rows,json_extract(conditions,'$.query') FROM ops_system_log_cleanup_audits").fetch_one(&db).await?;
    assert_eq!(audit, ("a".to_owned(), 1, "[redacted]".to_owned()));
    assert_eq!(
        api(&app, "GET", path, None, admin).await.1["data"]["total"],
        0
    );
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/ops/system-logs?component=fixture.unrelated",
            None,
            admin
        )
        .await
        .1["data"]["total"],
        1
    );
    Ok(())
}

#[tokio::test]
async fn runtime_logging_roundtrip_restart_access_and_reset() -> anyhow::Result<()> {
    const CONFIG: &str = "admin/ops/runtime/logging";
    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    assert_eq!(
        api(&app, "GET", CONFIG, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let baseline = api(&app, "GET", CONFIG, None, jwt).await.1["data"].clone();
    assert_eq!(baseline["persist_access_logs"], false);
    let updated=api(&app,"PUT",CONFIG,Some(json!({"level":" INFO ","persist_access_logs":true,
        "sampling_initial":3,"sampling_thereafter":2,"retention_days":45,"stacktrace_level":"none"})),jwt).await.1;
    assert_eq!(updated["data"]["level"], "info");
    assert_eq!(updated["data"]["updated_by_user_id"], "a");
    assert_eq!(updated["data"]["source"], "runtime_setting");
    assert_eq!(
        api(
            &app,
            "PUT",
            CONFIG,
            Some(json!({"retention_days":3651})),
            jwt
        )
        .await
        .0,
        400
    );
    drop(app);
    let store = easyapi::Store::open(&dir.path().join("app.sqlite")).await?;
    store.initialize_runtime_logging().await?;
    let (stop, job) = store.start_system_logs()?;
    let app = easyapi::router(store);
    assert_eq!(
        api(&app, "GET", CONFIG, None, jwt).await.1["data"],
        updated["data"]
    );
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/v1/usage")
                .body(axum::body::Body::empty())?,
        )
        .await?;
    assert_eq!(response.status(), 401);
    assert!(response.headers().contains_key("x-request-id"));
    drop(response);
    let reset = api(&app, "POST", "admin/ops/runtime/logging/reset", None, jwt)
        .await
        .1;
    assert_eq!(reset["data"]["source"], "baseline");
    assert_eq!(
        api(&app, "GET", CONFIG, None, jwt).await.1["data"],
        baseline
    );
    stop.send(()).unwrap();
    job.await?;
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT json_extract(extra,'$.path') FROM ops_system_logs WHERE component='http.access'",
    )
    .fetch_all(&db)
    .await?;
    assert_eq!(paths, ["/api/v1/admin/ops/runtime/logging"]);
    let audits:i64=sqlx::query_scalar("SELECT count(*) FROM ops_system_logs WHERE component='audit.log_config_change' AND json_extract(extra,'$.action')='reset'").fetch_one(&db).await?;
    assert_eq!(audits, 1);
    Ok(())
}

#[tokio::test]
async fn ops_resolution_aliases_share_state_and_cleanup() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO ops_unowned_count_errors VALUES(?,0)")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    for (family, resolved) in [
        ("errors", true),
        ("request-errors", false),
        ("upstream-errors", true),
    ] {
        let path = format!("admin/ops/{family}/{id}/resolve");
        assert_eq!(
            api(&app, "PUT", &path, Some(json!({"resolved":resolved})), jwt)
                .await
                .1["data"]["ok"],
            true
        );
        let (saved, at, actor): (bool, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT resolved,resolved_us,resolved_by FROM ops_error_resolutions WHERE id=?",
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(saved, resolved);
        assert_eq!(at.is_some(), resolved);
        assert!(actor.is_some());
    }
    sqlx::query("DELETE FROM ops_unowned_count_errors WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("admin/ops/errors/{id}/resolve");
    assert_eq!(api(&app, "PUT", &path, Some(json!({})), jwt).await.0, 404);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM ops_error_resolutions WHERE id=?")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn ops_error_lists_correlate_recovered_rows_and_keep_details_admin_only() -> anyhow::Result<()>
{
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let req = uuid::Uuid::now_v7().to_string();
    let recovered = uuid::Uuid::now_v7().to_string();
    let info = json!({"request_id":"batch-one","client_request_id":"shared","account_id":null});
    for (id, phase, status, upstream, metadata) in [
        (&req, "request", 400, None, info.clone()),
        (&recovered, "upstream", 200, Some(503), info),
    ] {
        sqlx::query("INSERT INTO user_error_events(id,user_id,created_us,phase,kind,status_code,upstream_status_code,
            model,endpoint,platform,message,error_body,stream,ops_context,ops_business_limited)
            VALUES(?,'b',unixepoch()*1000000-1,?,'example_error',?,?,'model','/v1/messages','anthropic','example','',0,?,0)")
            .bind(id).bind(phase).bind(status).bind(upstream).bind(metadata.to_string()).execute(&db).await?;
    }
    let get = async |path: &str| api(&app, "GET", path, None, jwt).await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await?;
    let (status, requests) =
        get("admin/ops/requests?kind=error&sort=duration_desc&request_id=batch-one").await;
    assert_eq!(status, 200);
    assert_eq!(requests["data"]["total"], 1);
    let failure = &requests["data"]["items"][0];
    assert_eq!(failure["error_id"], req);
    assert_eq!(failure["status_code"], 400);
    assert!(failure.get("duration_ms").is_none());
    let (_, list) = get("admin/ops/request-errors?view=all").await;
    assert_eq!(list["data"]["total"], 1);
    assert_eq!(list["data"]["items"][0]["id"], req);
    assert!(list["data"]["items"][0].get("error_body").is_none());
    let (_, providers) = get("admin/ops/upstream-errors?status_codes=503").await;
    assert_eq!(providers["data"]["items"][0]["id"], recovered);
    let path = format!("admin/ops/request-errors/{req}/upstream-errors?include_detail=1");
    let (status, result) = get(&path).await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["total"], 1);
    assert_eq!(result["data"]["items"][0]["upstream_status_code"], 503);
    let detail = format!("admin/ops/errors/{req}");
    assert_eq!(
        api(&app, "GET", &detail, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(get(&detail).await.1["data"]["user_email"], "b@example.test");
    assert_eq!(get("admin/ops/errors?resolved=maybe").await.0, 400);
    Ok(())
}

#[tokio::test]
async fn archived_requests_require_matching_sources_and_preserve_zero_duration()
-> anyhow::Result<()> {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let get = async |path: &str| api(&app, "GET", path, None, jwt).await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'fixture',1,NULL,NULL,'0','0','0');
        INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,ops_request_label)
        VALUES('use','b',unixepoch()*1000000-1,'model',1,1,0,'{\"duration_ms\":0}','display-id');")
        .execute(&db).await?;
    let success = "admin/ops/requests?kind=success&max_duration_ms=0&q=display&page_size=200";
    assert_eq!(get(success).await.0, 503);
    sqlx::query("INSERT INTO ops_usage_drilldown_manifest VALUES(1,'fixture',1)")
        .execute(&db)
        .await?;
    let (status, response) = get(success).await;
    assert_eq!(status, 200);
    let page = &response["data"];
    assert_eq!(page["page_size"], 100);
    assert_eq!(page["total"], 1);
    let item = &page["items"][0];
    assert_eq!(item["duration_ms"], 0);
    assert_eq!(item["stream"], true);
    assert_eq!(item["request_id"], "display-id");
    assert_eq!(item["platform"], "unknown");
    assert!(item.get("status_code").is_none());
    let all = "admin/ops/requests";
    assert_eq!(get(all).await.0, 503);
    sqlx::query("INSERT INTO legacy_error_manifest VALUES(1,'other',0,0,0,0,0,0,0,NULL,NULL)")
        .execute(&db)
        .await?;
    assert_eq!(get(all).await.0, 503);
    sqlx::query("UPDATE legacy_error_manifest SET source_id='fixture'")
        .execute(&db)
        .await?;
    assert_eq!(get(all).await.1["data"]["total"], 1);
    Ok(())
}

#[tokio::test]
async fn scoped_ops_permissions_match_the_upstream_catalog() -> anyhow::Result<()> {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await?;
    let admin = login(&app, "a").await;
    let missing = uuid::Uuid::now_v7().to_string();
    let resolve = format!("admin/ops/errors/{missing}/resolve");
    for (i, permission) in [
        "ops.read",
        "ops.errors.read",
        "ops.errors.resolve",
        "ops.alerts.read",
        "ops.alerts.write",
    ]
    .into_iter()
    .enumerate()
    {
        let (status, key) = api(&app, "POST","admin/settings/admin-api-keys",
            Some(json!({"name":permission,"enabled":true,"policy":{"global_permissions":[permission]}})),
            admin["access_token"].as_str()).await;
        assert_eq!(status, 200);
        for (j, (method, path, authorized)) in [
            ("GET", "admin/ops/auth-cache-invalidation/health", 200),
            ("GET", "admin/ops/requests", 200),
            ("PUT", resolve.as_str(), 404),
            ("GET", "admin/ops/alert-rules", 200),
            ("POST", "admin/ops/alert-rules", 400),
        ]
        .into_iter()
        .enumerate()
        {
            let body = if method == "PUT" {
                r#"{"resolved":true}"#
            } else {
                "{}"
            };
            let request = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"))
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("content-type", "application/json")
                .body(Body::from(body))?;
            let result = app.clone().oneshot(request).await?.status().as_u16();
            assert_eq!(
                result,
                if i == j { authorized } else { 403 },
                "{permission} {method} {path}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn ops_ws_browser_handshake_counts_and_disabled_close() -> anyhow::Result<()> {
    use futures_util::StreamExt;
    use std::{net::SocketAddr, time::Duration};
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{Error as WsError, Message, client::IntoClientRequest},
    };
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'ws',1,NULL,NULL,'60','0','0');
        INSERT INTO ops_request_manifest VALUES(1,'ws');
        INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc)
          VALUES('ok','b',unixepoch()*1000000,'example',1,0,0,'{\"input_tokens\":20,\"output_tokens\":10,\"cache_creation_tokens\":12,\"cache_read_tokens\":18}');
        INSERT INTO ops_imported_errors VALUES
          ('limited',unixepoch()*1000000,NULL,'openai',429,NULL,1,0,0),
          ('recovered',unixepoch()*1000000,NULL,'openai',200,503,0,1,0);").execute(&db).await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(
        axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .into_future(),
    );
    let connect = async |token: &str, protocol: &str| {
        let mut req = format!("ws://{addr}/api/v1/admin/ops/ws/qps")
            .into_client_request()
            .unwrap();
        req.headers_mut().insert(
            "sec-websocket-protocol",
            format!("{protocol}, jwt.{token}").parse().unwrap(),
        );
        req.headers_mut()
            .insert("origin", format!("http://{addr}").parse().unwrap());
        connect_async(req).await
    };
    assert!(
        matches!(connect(user["access_token"].as_str().unwrap(),"sub2api-admin").await,
        Err(WsError::Http(resp)) if resp.status()==403)
    );
    let jwt = admin["access_token"].as_str().unwrap();
    let (mut socket, resp) = connect(jwt, "easysub2api-admin").await?;
    assert_eq!(
        resp.headers()["sec-websocket-protocol"],
        "easysub2api-admin"
    );
    let Some(Ok(Message::Text(text))) =
        tokio::time::timeout(Duration::from_secs(10), socket.next()).await?
    else {
        anyhow::bail!("missing realtime traffic frame")
    };
    let payload: Value = serde_json::from_str(&text)?;
    assert_eq!(payload["type"], "qps_update");
    assert_eq!(
        payload["data"],
        json!({"request_count":2,"qps":0.0,"tps":1.0})
    );
    socket.close(None).await?;
    sqlx::query("INSERT INTO ops_settings(name,value) VALUES('ops_realtime_monitoring_enabled','false') ON CONFLICT(name) DO UPDATE SET value=excluded.value").execute(&db).await?;
    let (mut disabled, resp) = connect(jwt, "sub2api-admin").await?;
    assert_eq!(resp.headers()["sec-websocket-protocol"], "sub2api-admin");
    let Some(Ok(Message::Close(Some(frame)))) =
        tokio::time::timeout(Duration::from_secs(5), disabled.next()).await?
    else {
        anyhow::bail!("missing realtime-disabled close frame")
    };
    assert_eq!(u16::from(frame.code), 4001);
    assert_eq!(frame.reason, "realtime_disabled");
    server.abort();
    Ok(())
}

#[tokio::test]
async fn scoped_ops_and_admin_session_share_the_authenticated_panel_quota() -> anyhow::Result<()> {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (created,key)=api(&app,"POST","admin/settings/admin-api-keys",
        Some(json!({"name":"ops metrics","enabled":true,"policy":{"global_permissions":["ops.read"]}})),jwt).await;
    assert_eq!(created, 200);
    let (configured, _) = api(
        &app,
        "PUT",
        "admin/settings/panel-rate-limit",
        Some(json!({"enabled":true,"user_rpm":1,"exempt_admin":false})),
        jwt,
    )
    .await;
    assert_eq!(configured, 200);
    let path = "admin/ops/auth-cache-invalidation/health";
    let request = Request::get(format!("/api/v1/{path}"))
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::empty())?;
    assert_eq!(app.clone().oneshot(request).await?.status(), 200);
    assert_eq!(api(&app, "GET", path, None, jwt).await.0, 429);
    Ok(())
}
