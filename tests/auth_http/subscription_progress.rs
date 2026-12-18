use super::*;

const DAY_US: i64 = 86_400_000_000;
const ID: &str = "00000000-0000-7000-8000-000000000100";
const ADMIN: &str = "admin/subscriptions/00000000-0000-7000-8000-000000000100/progress";

async fn seeded_progress_fixture() -> (tempfile::TempDir, Router, sqlx::SqlitePool) {
    let (dir, app, db) = fixture().await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros() as i64;
    sqlx::raw_sql(&format!(
        r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO groups(id,name,platform,subscription_type,config) VALUES
          ('g-progress','Progress plan','openai','subscription',
           '{{"daily_limit_usd":10.00000001,"weekly_limit_usd":50,"monthly_limit_usd":100}}'),
          ('g-no-window','No-window plan','openai','subscription',
           '{{"daily_limit_usd":10,"weekly_limit_usd":50,"monthly_limit_usd":100}}'),
          ('g-unlimited','Unlimited plan','openai','subscription','{{"daily_limit_usd":0}}'),
          ('g-expired','Expired plan','openai','subscription',
           '{{"daily_limit_usd":10,"weekly_limit_usd":50,"monthly_limit_usd":100}}');
        INSERT INTO user_subscriptions(
          id,user_id,group_id,status,starts_at_us,expires_at_us,
          daily_usage,weekly_usage,monthly_usage,
          daily_window_start_us,weekly_window_start_us,monthly_window_start_us,
          created_at_us,updated_at_us
        ) VALUES
          ('{ID}','b','g-progress','active',{start},{expires},
           '3.0000000001','25.0000000000','120.0000000000',
           {daily},{weekly},{monthly},{now},{now}),
          ('sub-no-window','b','g-no-window','active',{start},{expires},
           '0','0','0',NULL,NULL,NULL,{now},{now}),
          ('sub-unlimited','b','g-unlimited','active',{start},{expires},
           '0','0','0',{daily},{weekly},{monthly},{now},{now}),
          ('sub-other','a','g-progress','active',{start},{expires},
           '1','1','1',{daily},{weekly},{monthly},{now},{now}),
          ('sub-expired','b','g-expired','active',{start},{expired},
           '1','1','1',{daily},{weekly},{monthly},{now},{now});"#,
        start = now - 40 * DAY_US,
        expires = now + 3 * DAY_US,
        expired = now - 1_000_000,
        daily = now - 2 * DAY_US,
        weekly = now - 2 * DAY_US,
        monthly = now - 10 * DAY_US,
    ))
    .execute(&db)
    .await
    .unwrap();
    (dir, app, db)
}

#[tokio::test]
async fn progress_requires_auth_and_scopes_user_results_to_active_owned_subscriptions() {
    let (_dir, app, _db) = seeded_progress_fixture().await;
    assert_eq!(
        api(&app, "GET", "subscriptions/progress", None, None)
            .await
            .0,
        401
    );

    let user = login(&app, "b").await;
    let token = user["access_token"].as_str();
    let (status, body) = api(&app, "GET", "subscriptions/progress", None, token).await;
    assert_eq!(status, 200);
    let rows = body["data"].as_array().unwrap();
    let ids: Vec<_> = rows
        .iter()
        .map(|row| row["subscription"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![ID, "sub-no-window", "sub-unlimited"]);
    assert!(
        rows.iter()
            .all(|row| row["progress"]["id"] == row["subscription"]["id"])
    );
    assert!(
        rows.iter()
            .all(|row| row["subscription"]["id"] != "sub-other")
    );
    assert!(
        rows.iter()
            .all(|row| row["subscription"]["id"] != "sub-expired")
    );
}

#[tokio::test]
async fn localized_names_and_sort_order_are_shared_by_member_reads_not_raw_progress() {
    let (_dir, app, db) = seeded_progress_fixture().await;
    sqlx::raw_sql(r#"UPDATE groups SET i18n='{"fr":{"name":"Abonnement"}}' WHERE id='g-progress';
        UPDATE user_subscriptions SET created_at_us=1 WHERE id='00000000-0000-7000-8000-000000000100';
        UPDATE user_subscriptions SET deleted_at=1 WHERE id='sub-no-window';"#).execute(&db).await.unwrap();
    let member = login(&app, "b").await;
    for (path, summary) in [("progress", false), ("summary", true)] {
        let request = Request::builder()
            .uri(format!("/api/v1/subscriptions/{path}?user_id=a"))
            .header(
                "authorization",
                format!("Bearer {}", member["access_token"].as_str().unwrap()),
            )
            .header("accept-language", "fr")
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(request).await.unwrap();
        assert_eq!(res.status(), 200);
        let v: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 256 * 1024).await.unwrap()).unwrap();
        let rows = (if summary {
            &v["data"]["subscriptions"]
        } else {
            &v["data"]
        })
        .as_array()
        .unwrap();
        assert_eq!(rows.len(), 2);
        if summary {
            assert_eq!(rows[0]["id"], "sub-unlimited");
            assert_eq!(rows[1]["id"], ID);
            assert_eq!(rows[1]["group_name"], "Abonnement");
        } else {
            assert_eq!(rows[0]["subscription"]["id"], "sub-unlimited");
            assert_eq!(rows[1]["subscription"]["group"]["name"], "Abonnement");
            assert_eq!(rows[1]["progress"]["group_name"], "Progress plan");
        }
    }
}

#[tokio::test]
async fn user_single_id_progress_is_not_a_published_route() {
    let (_dir, app, _db) = seeded_progress_fixture().await;
    let user = login(&app, "b").await;
    let token = user["access_token"].as_str();

    let (status, body) = api(
        &app,
        "GET",
        &format!("subscriptions/{ID}/progress"),
        None,
        token,
    )
    .await;
    assert_eq!(status, 404);
    assert!(body["data"].is_null());

    let (status, body) = api(&app, "GET", "subscriptions/sub-other/progress", None, token).await;
    assert_eq!(status, 404);
    assert!(body["data"].is_null());
}

#[tokio::test]
async fn summary_reports_active_monthly_total_and_owned_queue_without_inventing_progress_fields() {
    let (_dir, app, db) = seeded_progress_fixture().await;
    sqlx::raw_sql("UPDATE user_subscriptions SET monthly_usage='0.0000000001' WHERE id='sub-no-window';
        INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,created_at_us,updated_at_us)
        VALUES('m','b','g-progress','openai',1,'manual','PENDING',1,1),('n','a','g-progress','openai',1,'manual','PENDING',1,1)").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "GET", "subscriptions/summary", None, None)
            .await
            .0,
        401
    );
    let user = login(&app, "b").await;
    let (status, body) = api(
        &app,
        "GET",
        "subscriptions/summary",
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let s = &body["data"];
    assert_eq!(s["active_count"], 3);
    assert_eq!(s["total_used_points"].to_string(), "120.0000000001");
    assert_eq!(s["total_used_usd"], s["total_used_points"]);
    assert_eq!(s["pending_count"], 1);
    assert_eq!(s["pending"][0]["id"], "m");
    let item = &s["subscriptions"][0];
    assert_eq!(item["group_name"], "Progress plan");
    assert!(item.get("daily_used_usd").is_none());
    assert_eq!(item["weekly_used_points"].as_f64(), Some(25.0));
    assert_eq!(item["daily_limit_points"].to_string(), "10.00000001");
    assert!(item.get("daily_progress").is_none());
    assert!(!item["expires_at"].as_str().unwrap().contains('.'));
    assert_eq!(item["reset_cards"]["expiry_breakdown"], json!([]));
}

#[tokio::test]
async fn archived_group_is_skipped_only_for_progress_and_does_not_leak_the_other_owner() {
    let (_dir, app, db) = seeded_progress_fixture().await;
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id='g-progress'")
        .execute(&db)
        .await
        .unwrap();
    let member = login(&app, "b").await;
    for (path, count) in [("subscriptions/progress", 2), ("subscriptions/summary", 3)] {
        let (status, r) = api(&app, "GET", path, None, member["access_token"].as_str()).await;
        assert_eq!(status, 200);
        if path.ends_with("progress") {
            assert_eq!(r["data"].as_array().unwrap().len(), count);
        } else {
            assert_eq!(r["data"]["subscriptions"].as_array().unwrap().len(), count);
            assert_eq!(r["data"]["subscriptions"][0]["group_name"], "");
        }
    }
    let a = login(&app, "a").await;
    assert_eq!(
        api(&app, "GET", ADMIN, None, a["access_token"].as_str()).await,
        (404, json!({"code":404,"message":"Subscription not found"}))
    );
}

#[tokio::test]
async fn progress_calculates_all_windows_with_exact_values_and_clamps_overages() {
    let (_dir, app, _db) = seeded_progress_fixture().await;
    let user = login(&app, "b").await;
    let token = user["access_token"].as_str();

    let (status, body) = api(&app, "GET", "subscriptions/progress", None, token).await;
    assert_eq!(status, 200);
    let row = &body["data"][0];
    assert_eq!(row["subscription"]["daily_usage_points"], 0);
    assert_eq!(row["subscription"]["daily_window_start"], Value::Null);
    let progress = &row["progress"];
    assert_eq!(progress["group_name"], "Progress plan");
    assert!(progress["expires_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(progress["expires_in_days"], 3);

    let daily = &progress["daily"];
    assert_eq!(daily["limit_usd"].to_string(), "10.00000001");
    assert_eq!(daily["used_usd"].to_string(), "3.0000000001");
    assert_eq!(daily["remaining_usd"].to_string(), "7.0000000099");
    assert_eq!(daily["limit_points"], daily["limit_usd"]);
    assert_eq!(daily["used_points"], daily["used_usd"]);
    assert_eq!(daily["remaining_points"], daily["remaining_usd"]);
    assert!(daily["percentage"].as_f64().unwrap() > 29.999);
    assert!(daily["percentage"].as_f64().unwrap() < 30.001);
    assert_eq!(daily["resets_in_seconds"], 0);

    let weekly = &progress["weekly"];
    assert_eq!(weekly["limit_usd"], 50);
    assert_eq!(weekly["used_usd"], 25);
    assert_eq!(weekly["remaining_usd"], 25);
    assert_eq!(weekly["percentage"], 50);

    let monthly = &progress["monthly"];
    assert_eq!(monthly["limit_usd"], 100);
    assert_eq!(monthly["used_usd"], 120);
    assert_eq!(monthly["remaining_usd"], 0);
    assert_eq!(monthly["remaining_points"], 0);
    assert_eq!(monthly["percentage"], 100);
}

#[tokio::test]
async fn progress_omits_uninitialized_and_unlimited_windows() {
    let (_dir, app, _db) = seeded_progress_fixture().await;
    let user = login(&app, "b").await;
    let token = user["access_token"].as_str();

    let (status, body) = api(&app, "GET", "subscriptions/progress", None, token).await;
    assert_eq!(status, 200);
    for i in [1, 2] {
        let p = body["data"][i]["progress"].as_object().unwrap();
        for window in ["daily", "weekly", "monthly"] {
            assert!(!p.contains_key(window));
        }
    }
}

#[tokio::test]
async fn admin_progress_requires_admin_and_returns_dto_not_database_row() {
    let (_dir, app, _db) = seeded_progress_fixture().await;
    let user = login(&app, "b").await;
    let user_token = user["access_token"].as_str();
    assert_eq!(api(&app, "GET", ADMIN, None, user_token,).await.0, 403);

    let admin = login_only(&app, "a").await;
    let admin_token = admin["access_token"].as_str();
    assert_eq!(api(&app, "GET", ADMIN, None, admin_token).await.0, 423);
    admin_compliance::acknowledge_fixture(&app, admin_token).await;
    let (status, body) = api(&app, "GET", ADMIN, None, admin_token).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], ID);
    assert_eq!(body["data"]["group_name"], "Progress plan");
    assert!(body["data"].get("user_id").is_none());
    assert!(body["data"].get("daily_usage").is_none());

    let (status, body) = api(
        &app,
        "GET",
        "admin/subscriptions/00000000-0000-7000-8000-000000000999/progress",
        None,
        admin_token,
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body, json!({"code":404,"message":"Subscription not found"}));
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/subscriptions/invalid/progress",
            None,
            admin_token
        )
        .await
        .0,
        400
    );
}

#[tokio::test]
async fn admin_progress_obeys_subscription_read_policy() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    sqlx::raw_sql(
        r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('g-policy','Policy plan','openai','subscription');
        INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us)
        VALUES('00000000-0000-7000-8000-000000000100','b','g-policy','active',1,9999999999999999);
        INSERT INTO legacy_usage_manifest VALUES(1,'legacy',0,NULL,NULL,'0','0','0');"#,
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "GET", ADMIN, None, token,).await.0, 503);
}

#[tokio::test]
async fn expired_progress_uses_calendar_days_across_dst_and_never_updates_the_record() {
    let (dir, _, db) = seeded_progress_fixture().await;
    let app = easyapi::router_with_timezone(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
        chrono_tz::America::New_York,
    );
    let admin = login(&app, "a").await;
    let at = |s: &str| {
        chrono::DateTime::parse_from_rfc3339(s)
            .unwrap()
            .timestamp_micros()
    };
    let start = at("2024-11-02T16:00:00Z");
    let expires = at("2024-11-03T17:00:00Z");
    let window = at("2024-11-03T05:30:00Z");
    sqlx::query("UPDATE user_subscriptions SET starts_at_us=?,expires_at_us=?, daily_window_start_us=?,weekly_window_start_us=?,monthly_window_start_us=?,weekly_usage='0' WHERE id=?").bind(start).bind(expires).bind(window).bind(window).bind(window).bind(ID).execute(&db).await.unwrap();
    for (end, expected) in [
        (expires, "2024-11-03T17:00:00Z"),
        (expires + 1, "2024-11-04T05:00:00Z"),
    ] {
        sqlx::query("UPDATE user_subscriptions SET expires_at_us=? WHERE id=?")
            .bind(end)
            .bind(ID)
            .execute(&db)
            .await
            .unwrap();
        let (s, v) = api(&app, "GET", ADMIN, None, admin["access_token"].as_str()).await;
        assert_eq!(s, 200);
        let p = &v["data"];
        assert_eq!(p["expires_in_days"], 0);
        assert_eq!(p["daily"]["resets_at"], expected);
        assert_eq!(p["weekly"]["resets_at"], "2024-11-10T05:30:00Z");
        assert_eq!(p["monthly"]["resets_at"], "2024-12-03T05:30:00Z");
        assert_eq!(p["weekly"]["used_points"], 0);
        assert_eq!(p["weekly"]["percentage"], 0);
        assert_eq!(p["weekly"]["resets_in_seconds"], 0);
        let saved:(i64,i64,String,String)=sqlx::query_as("SELECT expires_at_us,daily_window_start_us,daily_usage,status FROM user_subscriptions WHERE id=?").bind(ID).fetch_one(&db).await.unwrap();
        assert_eq!(saved, (end, window, "3.0000000001".into(), "active".into()));
    }
    sqlx::query("UPDATE user_subscriptions SET deleted_at=1 WHERE id=?")
        .bind(ID)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", ADMIN, None, admin["access_token"].as_str()).await,
        (404, json!({"code":404,"message":"Subscription not found"}))
    );
}
