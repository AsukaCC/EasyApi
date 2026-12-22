use super::*;

#[tokio::test]
async fn original_account_modal_reads_imported_snapshot_and_distinguishes_missing_accounts() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let expired = now - chrono::Duration::seconds(1);
    let run = uuid::Uuid::now_v7().to_string();
    let snapshot = json!({"id":run,"model":"fixture","status":"waiting","started_at":now-chrono::Duration::hours(1),"expires_at":expired,"unrecognized":"private fixture"});
    let account = json!({"name":"fingerprint history fixture","platform":"openai","type":"apikey",
        "credentials":{"api_key":"synthetic-fingerprint-only"},"extra":{"model_fingerprint":snapshot}});
    let (_, imported) = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":[account],"proxies":[]}})),
        token,
    )
    .await;
    assert_eq!(imported["data"]["account_created"], 1);
    let (_, list) = api(&app, "GET", "admin/accounts", None, token).await;
    let account = list["data"]["items"][0]["id"].as_str().unwrap();
    let path = format!("admin/accounts/{account}/model-fingerprint");
    assert_eq!(
        api(&app, "GET", &path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, latest) = api(&app, "GET", &path, None, token).await;
    assert_eq!(status, 200);
    let latest = &latest["data"];
    assert_eq!(latest["id"], run);
    assert_eq!(latest["status"], "failed");
    assert_eq!(latest["error"], "interrupted");
    assert_eq!(latest["finished_at"], latest["expires_at"]);
    assert!(latest.get("unrecognized").is_none());
    let missing = format!("admin/accounts/{}/model-fingerprint", uuid::Uuid::now_v7());
    assert_eq!(api(&app, "GET", &missing, None, token).await.0, 404);
    let (status, history) = api(
        &app,
        "GET",
        &format!("{missing}/history?page=garbled&page_size=150"),
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        history["data"],
        json!({"items":[],"page":1,"page_size":100,"total":0})
    );
}

#[tokio::test]
async fn fingerprint_key_choices_require_owner_balance_and_a_shared_active_group() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let user = member["access_token"].as_str();
    let account = &account_batch_reset::seed(&app, jwt.unwrap(), &["picker"]).await[0];
    let path = format!("admin/accounts/{account}/model-fingerprint/api-keys");
    let group = uuid::Uuid::now_v7().to_string();
    let other = uuid::Uuid::now_v7().to_string();
    for id in [&group, &other] {
        sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?1,?1,'openai')")
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(account)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let create = async |name: &str, token: Option<&str>| {
        let (status, reply) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":name,"group_id":group})),
            token,
        )
        .await;
        assert_eq!(status, 200);
        reply["data"].clone()
    };
    let own = create("Case Picker", jwt).await;
    let foreign = create("Other owner's key", user).await;
    let exhausted = create("exhausted", jwt).await;
    let expired = create("expired", jwt).await;
    sqlx::query("UPDATE personal_keys SET quota_used='1.00000001',policy=json_set(policy,'$.quota',1.00000001) WHERE id=?")
        .bind(exhausted["id"].as_str()).execute(&db).await.unwrap();
    sqlx::query("UPDATE personal_keys SET expires_at='2020-01-01T00:00:00Z' WHERE id=?")
        .bind(expired["id"].as_str())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE personal_keys SET group_id=?,ordered_groups=json_array(?,?) WHERE id=?")
        .bind(&other)
        .bind(&other)
        .bind(&group)
        .bind(own["id"].as_str())
        .execute(&db)
        .await
        .unwrap();
    let only = json!([{"id":own["id"],"name":own["name"]}]);
    for query in [
        String::new(),
        "?search=cAsE".to_owned(),
        format!("?search={}", own["key"].as_str().unwrap()),
    ] {
        let (status, reply) = api(&app, "GET", &format!("{path}{query}"), None, jwt).await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"], only);
        assert!(!reply.to_string().contains(foreign["id"].as_str().unwrap()));
    }
    assert_eq!(api(&app, "GET", &path, None, user).await.0, 403);
    for platform in ["anthropic", "composite"] {
        sqlx::query("UPDATE groups SET platform=? WHERE id=?")
            .bind(platform)
            .bind(&group)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            api(&app, "GET", &path, None, jwt).await.1["data"],
            json!([])
        );
    }
    sqlx::query("UPDATE groups SET platform='openai' WHERE id=?")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await.1["data"], only);
    sqlx::query("UPDATE groups SET status='inactive' WHERE id=?")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"],
        json!([])
    );
}

#[tokio::test]
async fn native_fingerprint_catalog_uses_account_mappings_and_rechecks_key_state() {
    let (_dir, app, db) = fixture().await;
    let administrator = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = administrator["access_token"].as_str();
    let member_token = member["access_token"].as_str();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?1,?1,'openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let account = json!({"name":"native fixture","platform":"openai","type":"setup-token",
        "credentials":{"model_mapping":{"public":"claude-opus-4-6","alias":"claude-opus-4-6","media":"image-demo","other":"fixture","wild":"claude-*"}},
        "extra":{"upstream_model_metadata":{"models":{"fixture":{"supported_reasoning_levels":["low"]}}}}});
    let imported = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":[account],"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(imported.1["data"]["account_created"], 1);
    let account: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='native fixture'")
            .fetch_one(&db)
            .await
            .unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(&account)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let key = async |who| {
        let (status, res) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":"model selection","group_id":group})),
            who,
        )
        .await;
        assert_eq!(status, 200);
        res["data"]["id"].as_str().unwrap().to_owned()
    };
    let own = key(jwt).await;
    let other = key(member_token).await;
    let path = format!("admin/accounts/{account}/model-fingerprint/models");
    let read =
        async |key: &str| api(&app, "GET", &format!("{path}?api_key_id={key}"), None, jwt).await;
    assert_eq!(read("").await.1["reason"], "FINGERPRINT_API_KEY_REQUIRED");
    assert_eq!(
        read(&other).await.1["reason"],
        "FINGERPRINT_API_KEY_FORBIDDEN"
    );
    let (status, reply) = read(&own).await;
    assert_eq!(status, 200);
    assert_eq!(
        reply["data"],
        json!([
            {"id":"claude-opus-4-6","display_name":"claude-opus-4-6","reasoning_levels":["low","medium","high","max"]},
            {"id":"fixture","display_name":"fixture","reasoning_levels":["low"]}
        ])
    );
    let root = format!("admin/accounts/{account}/model-fingerprint");
    let form = json!({"api_key_id":own,"model_id":"fixture","reasoning_effort":"low"});
    let start = async || api(&app, "POST", &root, Some(form.clone()), jwt).await;
    let (first, second) = tokio::join!(start(), start());
    let (job, conflict) = if first.0 == 200 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(conflict.0, 409);
    assert_eq!(conflict.1["reason"], "MODEL_FINGERPRINT_RUNNING");
    let queued = &job.1["data"];
    assert_eq!(queued["status"], "queued");
    assert_eq!(queued["protocol"], "native");
    assert_eq!(queued["source"], "manual");
    let cancel = format!("{}/{}/cancel", root, queued["id"].as_str().unwrap());
    assert_eq!(api(&app, "POST", &cancel, None, member_token).await.0, 403);
    let wrong = format!("{}/{}/cancel", root, uuid::Uuid::new_v4());
    assert_eq!(
        api(&app, "POST", &wrong, None, jwt).await.1["reason"],
        "MODEL_FINGERPRINT_CHANGED"
    );
    let cancelled = api(&app, "POST", &cancel, None, jwt).await.1["data"].clone();
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(
        cancelled,
        api(&app, "POST", &cancel, None, jwt).await.1["data"]
    );
    assert_eq!(
        cancelled,
        api(&app, "GET", &root, None, jwt).await.1["data"]
    );
    let history = api(&app, "GET", &format!("{root}/history"), None, jwt)
        .await
        .1;
    assert_eq!(history["data"]["items"], json!([]));
    assert_eq!(history["data"]["total"], 0);
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=?")
        .bind(&account)
        .execute(&db)
        .await
        .unwrap();
    let (status, skipped) = start().await;
    assert_eq!(status, 200);
    assert_eq!(skipped["data"]["status"], "skipped");
    assert_eq!(skipped["data"]["error"], "account_unavailable");
    let history = api(&app, "GET", &format!("{root}/history"), None, jwt).await.1;
    assert_eq!(history["data"]["items"], json!([]));
    assert_eq!(history["data"]["total"], 0);
    assert_eq!(api(&app, "POST", &cancel, None, jwt).await.0, 409);
    sqlx::query("UPDATE upstream_account_data SET schedulable=1 WHERE account_id=?")
        .bind(&account)
        .execute(&db)
        .await
        .unwrap();
    let schedule = format!("admin/accounts/{account}/model-fingerprint/schedule");
    let (_, empty) = api(&app, "GET", &schedule, None, jwt).await;
    assert_eq!(empty["data"]["enabled"], false);
    assert_eq!(empty["data"]["tests_per_day"], 24);
    assert_eq!(empty["data"]["next_run_at"], "0001-01-01T00:00:00Z");
    let mut form = json!({"enabled":true,"options":{"api_key_id":own,"model_id":"fixture","reasoning_effort":"low"},
        "time_window":{"start_hour":9,"end_hour":11,"timezone":"Asia/Kathmandu"},"tests_per_day":3});
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), member_token)
            .await
            .0,
        403
    );
    let (status, saved) = api(&app, "PUT", &schedule, Some(form.clone()), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["options"]["protocol"], "native");
    assert_eq!(
        saved["data"],
        api(&app, "GET", &schedule, None, jwt).await.1["data"]
    );
    form["options"]["reasoning_effort"] = "max".into();
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), jwt).await.1["reason"],
        "INVALID_REASONING_EFFORT"
    );
    form["tests_per_day"] = 121.into();
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), jwt).await.1["reason"],
        "INVALID_FINGERPRINT_FREQUENCY"
    );
    assert_eq!(
        saved["data"],
        api(&app, "GET", &schedule, None, jwt).await.1["data"]
    );
    sqlx::query("UPDATE groups SET status='inactive' WHERE id=?")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(&own).await.1["reason"], "FINGERPRINT_API_KEY_PLATFORM");
    sqlx::query("UPDATE personal_keys SET expires_at='2024-01-01T00:00:00Z' WHERE id=?")
        .bind(&own)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(&own).await.1["reason"], "FINGERPRINT_API_KEY_INACTIVE");
    form["tests_per_day"] = 1.into();
    assert_eq!(
        api(&app, "PUT", &schedule, Some(form.clone()), jwt).await.1["reason"],
        "FINGERPRINT_API_KEY_INACTIVE"
    );
    form["enabled"] = false.into();
    let (status, disabled) = api(&app, "PUT", &schedule, Some(form), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(disabled["data"]["enabled"], false);
    assert_eq!(api(&app, "GET", &path, None, member_token).await.0, 403);
}

#[tokio::test]
async fn archived_anthropic_fingerprint() {
    archived_probe("apikey").await;
}

#[tokio::test]
async fn archived_bedrock_fingerprint() {
    archived_probe("bedrock").await;
}
async fn archived_probe(kind: &str) {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let field = if kind == "bedrock" {
        "aws_secret_access_key"
    } else {
        "api_key"
    };
    let row = json!({
        "name": "legacy", "platform": "anthropic", "type": kind,
        "credentials": { (field): uuid::Uuid::new_v4(), "base_url": "https://fixture.invalid" }
    });
    let id = account_connection::import_archived_account(&app, &db, jwt, row).await;
    let path = format!("admin/accounts/{id}/model-fingerprint");
    let before: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    for (token, status) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (jwt, 404),
    ] {
        let payload =
            json!({"model_id":"legacy","api_key_id":uuid::Uuid::now_v7(),"protocol":"auto"});
        assert_eq!(
            api(&app, "POST", &path, Some(payload), token).await.0,
            status
        );
    }
    let after: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(before == after);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}
