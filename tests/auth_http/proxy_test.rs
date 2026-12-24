use super::*;

#[tokio::test]
async fn manual_test_checks_access_and_returns_failure_as_a_measurement() {
    let (_dir, app, db) = fixture().await;
    let admin = login_only(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let missing = "admin/proxies/00000000-0000-4000-8000-000000000011/test";
    for (token, status) in [(None, 401), (member["access_token"].as_str(), 403)] {
        assert_eq!(api(&app, "POST", missing, None, token).await.0, status);
    }
    assert_eq!(
        api(&app, "POST", "admin/proxies/bad/test", None, jwt)
            .await
            .0,
        400
    );
    let absent = api(&app, "POST", missing, None, jwt).await;
    assert_eq!(absent.0, 404);
    assert_eq!(absent.1["reason"], "PROXY_NOT_FOUND");
    // The imported host cannot form a transport URL. This test needs no network.
    let row = json!({"name":"Offline","protocol":"http","host":"invalid/path","port":1,"status":"inactive"});
    let file = json!({"data":{"accounts":[],"proxies":[row]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(file), jwt)
            .await
            .1["data"]["proxy_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies")
        .fetch_one(&db)
        .await
        .unwrap();
    // File import now performs its own initial probe. Seed the prior successful
    // sample only after that observation has committed.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM proxy_latency WHERE proxy_id=?)",
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let prior = json!({"latency_status":"success","latency_ms":1,"ip_address":"192.0.2.4","city":"Old","quality_grade":"A","quality_score":97,"quality_cf_ray":"fixture-private"});
    sqlx::query("UPDATE proxy_latency SET observation=?,timezone=? WHERE proxy_id=?")
        .bind(prior.to_string())
        .bind("Etc/UTC")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("admin/proxies/{}/test", id.replace('-', ""));
    let (status, result) = api(&app, "POST", &path, Some(json!({"url":"ignored"})), jwt).await;
    assert_eq!(status, 200);
    let reply = &result["data"];
    assert_eq!(reply["success"], false);
    assert!(
        reply["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty() && !m.contains("invalid/path"))
    );
    assert_eq!(reply.as_object().unwrap().len(), 2);
    let observed = api(&app, "GET", "admin/proxies", None, jwt).await.1["data"]["items"][0].clone();
    assert_eq!(observed["latency_status"], "failed");
    assert_eq!(observed["latency_message"], reply["message"]);
    for field in [
        "latency_ms",
        "timezone",
        "ip_address",
        "city",
        "quality_cf_ray",
    ] {
        assert!(observed.get(field).is_none());
    }
    assert_eq!(observed["quality_score"], 97);
    assert_eq!(observed["quality_grade"], "A");
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT timezone FROM proxy_latency")
            .fetch_one(&db)
            .await
            .unwrap(),
        "Etc/UTC"
    );
    let raw = format!("admin/proxies/{id}");
    assert!(
        api(&app, "GET", &raw, None, jwt).await.1["data"]
            .get("latency_status")
            .is_none()
    );
    // A cache failure cannot turn a completed connection test into an HTTP error.
    sqlx::query("CREATE TRIGGER refuse_latency BEFORE UPDATE ON proxy_latency BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    assert_eq!(api(&app, "POST", &path, None, jwt).await.1["data"], *reply);
    sqlx::query("DROP TRIGGER refuse_latency")
        .execute(&db)
        .await
        .unwrap();
    let recorded = async || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM system_test_requests
        WHERE actor_id='system-test' AND purpose='proxy' AND outcome='failed'",
        )
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let count = recorded().await;
    assert!(count >= 2);
    let writer = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let (status, busy) = api(&app, "POST", &path, None, jwt).await;
    writer.rollback().await.unwrap();
    assert_eq!(
        status, 200,
        "a busy observation cache still allows WAL readers to authorize the measurement"
    );
    assert_eq!(busy["data"], *reply);
    tokio::time::timeout(std::time::Duration::from_secs(6), async {
        while recorded().await == count {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(recorded().await, count + 1);
    assert_eq!(api(&app, "DELETE", &raw, None, jwt).await.0, 200);
    assert_eq!(
        api(&app, "POST", &path, None, jwt).await.1["reason"],
        "PROXY_NOT_FOUND"
    );
}

#[tokio::test]
async fn quality_report_uses_original_grade_when_base_is_offline() {
    let (_dir, app, _) = fixture().await;
    let admin = login_only(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let missing = "admin/proxies/00000000-0000-4000-8000-000000000011/quality-check";
    for (token, status) in [(None, 401), (member["access_token"].as_str(), 403)] {
        assert_eq!(api(&app, "POST", missing, None, token).await.0, status);
    }
    let bad = api(&app, "POST", "admin/proxies/xyz/quality-check", None, jwt).await;
    assert_eq!(bad.0, 400);
    assert_eq!(
        api(&app, "POST", missing, None, jwt).await.1["reason"],
        "PROXY_NOT_FOUND"
    );
    let file = json!({"data":{"proxies":[{"name":"Offline","protocol":"http","host":"invalid/path","port":1,"status":"inactive"}],"accounts":[]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(file), jwt)
            .await
            .1["data"]["proxy_created"],
        1
    );
    let list = api(&app, "GET", "admin/proxies", None, jwt).await.1;
    let id = list["data"]["items"][0]["id"].as_str().unwrap();
    let target = format!("admin/proxies/{}/quality-check", id.replace('-', ""));
    let (status, body) = api(&app, "POST", &target, Some(json!({"ignored":true})), jwt).await;
    assert_eq!(status, 200);
    let result = &body["data"];
    assert!(result["checked_at"].as_i64().unwrap() > 0);
    let summary = "通过 0 项，告警 0 项，失败 1 项，挑战 0 项";
    assert_eq!(
        *result,
        json!({"proxy_id":id,"checked_at":result["checked_at"],"score":78,"grade":"B",
        "summary":summary,"passed_count":0,"warn_count":0,"failed_count":1,"challenge_count":0,
        "items":[{"target":"base_connectivity","status":"fail","message":"failed to create proxy client"}]})
    );
    let listing = api(&app, "GET", "admin/proxies", None, jwt).await.1;
    let row = &listing["data"]["items"][0];
    assert_eq!(row["quality_checked"], result["checked_at"]);
    assert_eq!(row["quality_status"], "failed");
    assert_eq!(row["quality_score"], 78);
    assert_eq!(row["latency_status"], "failed");
    assert!(row.get("quality_cf_ray").is_none());
    assert_eq!(
        api(&app, "DELETE", &format!("admin/proxies/{id}"), None, jwt)
            .await
            .0,
        200
    );
    assert_eq!(
        api(&app, "POST", &target, None, jwt).await.1["reason"],
        "PROXY_NOT_FOUND"
    );
}
