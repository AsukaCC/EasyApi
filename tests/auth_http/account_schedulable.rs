use super::*;

async fn raw(app: &Router, id: &str, token: &str, body: Body) -> (u16, Value) {
    let req = Request::post(format!("/api/v1/admin/accounts/{id}/schedulable"))
        .header("authorization", format!("Bearer {token}"))
        .body(body)
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    (
        response.status().as_u16(),
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap())
            .unwrap_or(Value::Null),
    )
}

async fn records(app: &Router, jwt: Option<&str>, names: &[&str]) -> Vec<String> {
    let accounts: Vec<_> = names.iter().map(|name| json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()},"extra":{"codex_7d_used_percent":12}})).collect();
    let receipt = api(
        app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"proxies":[],"accounts":accounts}})),
        jwt,
    )
    .await;
    assert_eq!(receipt.1["data"]["account_created"], names.len());
    let rows = api(app, "GET", "admin/accounts", None, jwt).await.1;
    rows["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn fixed_json_contract_and_admin_boundary() {
    let (_dir, app, db) = fixture().await;
    let auth = login_only(&app, "a").await;
    let member = login(&app, "b").await;
    let token = auth["access_token"].as_str().unwrap();
    let jwt = Some(token);
    let absent = uuid::Uuid::now_v7().to_string();
    let path = format!("admin/accounts/{absent}/schedulable");
    for (who, code) in [(None, 401), (member["access_token"].as_str(), 403)] {
        assert_eq!(api(&app, "POST", &path, None, who).await.0, code);
    }
    assert_eq!(
        raw(&app, "invalid", token, Body::empty()).await.1["message"],
        "Invalid account ID"
    );
    let gone = raw(&app, &absent, token, Body::from("{}")).await;
    assert_eq!(
        (gone.0, gone.1["reason"].as_str()),
        (404, Some("ACCOUNT_NOT_FOUND"))
    );
    let ids = records(&app, jwt, &["A", "B"]).await;
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    let id = &ids[0];
    let path_id = id.replace('-', "").to_uppercase();
    for (body, expected) in [
        (
            r#"{"ScHeDuLaBlE":true,"noise":{"schedulable":false}}"#,
            Some(true),
        ),
        (
            r#"{"schedulable":false,"schedulable":true,"Schedulable":null}"#,
            Some(true),
        ),
        (r#"{"schedulable":false} trailing"#, Some(false)),
        ("{}", Some(false)),
        ("null", Some(false)),
        (r#"{"schedulable":null}"#, Some(false)),
        (r#"{"schedulable":"false"}"#, None),
        (r#"{"schedulable":1}"#, None),
        ("[]", None),
        ("99999999999999999999999999999999", None),
        (r#"{"schedulable":"bad","schedulable":true}"#, None),
        ("", None),
        ("{", None),
    ] {
        let (code, reply) = raw(&app, &path_id, token, Body::from(body)).await;
        if let Some(enabled) = expected {
            assert_eq!(code, 200);
            let row = &reply["data"];
            assert_eq!(row["schedulable"], enabled);
            assert_eq!(row["current_concurrency"], 0);
            assert_eq!(
                row,
                &api(&app, "GET", &format!("admin/accounts/{id}"), None, jwt)
                    .await
                    .1["data"]
            );
            assert!(row["credentials"].get("api_key").is_none());
        } else {
            assert_eq!(code, 400);
            if body.starts_with(r#"{"schedulable":""#) {
                assert_eq!(
                    reply["message"],
                    "Invalid request: json: cannot unmarshal string into Go struct field SetSchedulableRequest.schedulable of type bool"
                );
            }
        }
    }
    let db_clone = db.clone();
    let revoke = Body::from_stream(futures_util::stream::once(async move {
        sqlx::query("UPDATE users SET role='user' WHERE id='a'")
            .execute(&db_clone)
            .await
            .unwrap();
        Ok::<_, std::convert::Infallible>(axum::body::Bytes::from_static(
            br#"{"schedulable":true}"#,
        ))
    }));
    assert_eq!(raw(&app, id, token, revoke).await.0, 401);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM account_scheduler_events WHERE account_id=? AND event_type='account_changed' AND payload='null'").bind(id).fetch_one(&db).await.unwrap(),1);
    // Reading a pending upstream event releases its key for subsequent changes.
    sqlx::query("UPDATE account_scheduler_events SET dedup_key=NULL WHERE account_id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET role='admin' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    let restored = login(&app, "a").await;
    let token = restored["access_token"].as_str().unwrap();
    assert_eq!(raw(&app, id, token, Body::from("{}")).await.0, 200);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM account_scheduler_events WHERE account_id=?"
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap(),
        2
    );
    let flags:Vec<bool>=sqlx::query_scalar("SELECT schedulable FROM upstream_account_data JOIN upstream_accounts ON id=account_id ORDER BY name").fetch_all(&db).await.unwrap();
    assert_eq!(flags, [false, true]);
}

#[tokio::test]
async fn schedulable_transaction_and_runtime_filters() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let token = auth["access_token"].as_str().unwrap();
    let jwt = Some(token);
    let ids = records(&app, jwt, &["A", "B", "C", "D", "E"]).await;
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    let id = &ids[0];
    let path = format!("admin/accounts/{id}");
    let before = api(&app, "GET", &path, None, jwt).await.1;
    sqlx::query("CREATE TRIGGER fail_event BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(raw(&app, id, token, Body::from("{}")).await.0, 503);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.1, before);
    sqlx::query("DROP TRIGGER fail_event")
        .execute(&db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        raw(&app, id, token, Body::from("{}")),
        raw(&app, id, token, Body::from("{}"))
    );
    assert_eq!([a.0, b.0], [200, 200]);
    let (projection, updated): (String, String) = sqlx::query_as(
        "SELECT quota_projection,updated_at FROM upstream_account_data WHERE account_id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    let observed: Value = serde_json::from_str(&projection).unwrap();
    assert_eq!(
        observed["samples"][0]["observed"],
        chrono::DateTime::parse_from_rfc3339(&updated)
            .unwrap()
            .timestamp_micros()
    );
    sqlx::query("UPDATE upstream_account_data SET rate_limit_reset_at=unixepoch()+600 WHERE account_id IN (?,?)").bind(&ids[1]).bind(&ids[2]).execute(&db).await.unwrap();
    sqlx::query("UPDATE upstream_account_data SET temp_unschedulable_until=unixepoch()+600,schedulable=0 WHERE account_id=?").bind(&ids[2]).execute(&db).await.unwrap();
    sqlx::query("UPDATE upstream_account_data SET status='disabled',temp_unschedulable_until=unixepoch()+600 WHERE account_id=?").bind(&ids[3]).execute(&db).await.unwrap();
    sqlx::query("UPDATE upstream_account_data SET rate_limit_reset_at=unixepoch(),temp_unschedulable_until=unixepoch(),overload_until=unixepoch()+600 WHERE account_id=?").bind(&ids[4]).execute(&db).await.unwrap();
    for (filter, index, deadline) in [
        ("active", 4, "overload_until"),
        ("unschedulable", 0, ""),
        ("rate_limited", 1, "rate_limit_reset_at"),
        ("temp_unschedulable", 2, "temp_unschedulable_until"),
        ("disabled", 3, "temp_unschedulable_until"),
    ] {
        let (code, page) = api(
            &app,
            "GET",
            &format!("admin/accounts?status={filter}"),
            None,
            jwt,
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(page["data"]["total"], 1);
        let row = &page["data"]["items"][0];
        assert_eq!(row["id"], ids[index]);
        if !deadline.is_empty() {
            assert!(row[deadline].as_str().unwrap().ends_with('Z'));
        }
    }
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(raw(&app, id, token, Body::from("{}")).await.0, 404);
    sqlx::query("DELETE FROM upstream_account_data WHERE account_id=?")
        .bind(&ids[1])
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(raw(&app, &ids[1], token, Body::from("{}")).await.0, 503);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account_scheduler_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn temporary_block_survives_manual_enable_on_native_route() {
    use axum::{Json, routing::post};
    let (dir, _, db) = native_fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mock = Router::new().route(
        "/v1/responses/input_tokens",
        post(|| async { Json(json!({"input_tokens":23})) }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin)).unwrap(),
    )
    .unwrap();
    sqlx::query(
        "UPDATE groups SET config=json_set(config,'$.allow_messages_dispatch',json('true'))",
    )
    .execute(&db)
    .await
    .unwrap();
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let key = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"route","group_id":"00000000-0000-7000-8000-000000000001"})),
        jwt,
    )
    .await
    .1;
    let data = json!({"data":{"proxies":[],"accounts":[{"name":"candidate","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7(),"base_url":origin}}]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(data), jwt)
            .await
            .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?, '00000000-0000-7000-8000-000000000001')",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE upstream_account_data SET temp_unschedulable_until=unixepoch()+600,schedulable=0",
    )
    .execute(&db)
    .await
    .unwrap();
    let update = api(
        &app,
        "POST",
        &format!("admin/accounts/{id}/schedulable"),
        Some(json!({"schedulable":true})),
        jwt,
    )
    .await;
    assert_eq!(update.1["data"]["schedulable"], true);
    let count = || {
        count_tokens::count(
            &app,
            key["data"]["key"].as_str().unwrap(),
            r#"{"model":"gpt-4.1-mini","messages":[{"role":"user","content":"fixture"}]}"#,
        )
    };
    assert_eq!(count().await.0, 503);
    sqlx::query("UPDATE upstream_account_data SET temp_unschedulable_until=unixepoch()")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(count().await, (200, json!({"input_tokens":23})));
    for (flag, expected) in [(false, 503), (true, 200)] {
        let (status, result) = api(
            &app,
            "POST",
            "admin/accounts/bulk-update",
            Some(json!({"account_ids":[&id],"schedulable":flag})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(result["data"]["success_ids"], json!([&id]));
        assert_eq!(count().await.0, expected);
    }
    server.abort();
}

#[tokio::test]
async fn scoped_status_and_full_bulk_use_the_current_group_membership() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let ids = records(&app, jwt, &["status-target"]).await;
    let id = &ids[0];
    let group = "00000000-0000-7000-8000-000000000001";
    let issue = |policy| issue_admin_key(&app, jwt, policy);
    let scoped = issue(
        json!({"rules":[{"permissions":["accounts.status"],"group_ids":[group],
        "account_types":["apikey"],"platforms":["openai"]}]}),
    )
    .await;
    let full = issue(json!({"full_access":true})).await;
    let post = async |key: &str, path: &str, body: Value| {
        let request = Request::post(format!("/api/v1/admin/accounts/{path}"))
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = app.clone().oneshot(request).await.unwrap();
        (
            res.status().as_u16(),
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 65536).await.unwrap())
                .unwrap(),
        )
    };
    let bulk = json!({"account_ids":[id],"concurrency":9,"group_ids":[group]});
    assert_eq!(post(&scoped, "bulk-update", bulk.clone()).await.0, 403);
    let (status, applied) = post(&full, "bulk-update", bulk).await;
    assert_eq!(status, 200);
    assert_eq!(applied["data"]["success_ids"], json!([id]));
    let mapper = issue(
        json!({"rules":[{"permissions":["accounts.models.write"],"group_ids":[group],
        "account_types":["apikey"],"platforms":["openai"]}]}),
    )
    .await;
    let missing = uuid::Uuid::now_v7().to_string();
    let mapping = json!({"public-model":"target-model"});
    let patch = json!({"account_ids":[id,missing,id],"credentials":{"model_mapping":mapping}});
    let (code, mixed) = post(&mapper, "bulk-update", patch.clone()).await;
    assert_eq!(code, 200);
    assert_eq!(mixed["data"]["success_ids"], json!([id]));
    assert_eq!(mixed["data"]["failed_ids"], json!([missing]));
    assert_eq!(
        mixed["data"]["results"],
        json!([
        {"account_id":id,"success":true},{"account_id":missing,"success":false,"error":"账户不存在"}])
    );
    let mut invalid = patch.clone();
    invalid["filters"] = Value::Null;
    assert_eq!(post(&mapper, "bulk-update", invalid).await.0, 400);
    let mut denied = patch;
    denied["concurrency"] = json!(7);
    denied["credentials"]["model_mapping"] = json!({});
    let (code, failed) = post(&mapper, "bulk-update", denied).await;
    assert_eq!(code, 200);
    assert_eq!(failed["data"]["success"], 0);
    assert_eq!(failed["data"]["results"][0]["error"], "操作未授权");
    let detail = api(&app, "GET", &format!("admin/accounts/{id}"), None, jwt).await;
    assert_eq!(detail.0, 200);
    assert_eq!(detail.1["data"]["credentials"]["model_mapping"], mapping);
    let edit = async |key: &str, body: Value| {
        let req = Request::put(format!("/api/v1/admin/accounts/{id}"))
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        (
            res.status().as_u16(),
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 65536).await.unwrap())
                .unwrap(),
        )
    };

    let operator = issue(
        json!({"rules":[{"permissions":["accounts.network","accounts.credentials"],
        "group_ids":[group],"platforms":["openai"],"account_types":["apikey"]}]}),
    )
    .await;
    let proxy = json!({"name":"scoped-network-fixture","host":"fixture.invalid","port":8080,"protocol":"http"});
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/proxies/data",
            Some(json!({"data":{"proxies":[proxy],"accounts":[]}})),
            jwt
        )
        .await
        .0,
        200
    );
    let proxy_id: String = sqlx::query_scalar(
        "SELECT id FROM current_upstream_proxies WHERE name='scoped-network-fixture'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let assignment = || {
        sqlx::query_scalar::<_, Option<String>>("SELECT proxy_id FROM upstream_accounts WHERE id=?")
            .bind(id)
            .fetch_one(&db)
    };
    let patch = json!({"proxy_mode":"least_used","credentials":{"plan_type":"Pro","expires_at":1800000000}});
    assert_eq!(edit(&mapper, patch.clone()).await.0, 403);
    let (code, reply) = edit(&operator, patch).await;
    assert_eq!(code, 200);
    assert_eq!(reply["data"], json!({"id":id,"status":"active"}));
    assert_eq!(edit(&operator, json!({"proxy_id":null})).await.0, 200);
    assert_eq!(
        assignment().await.unwrap().as_deref(),
        Some(proxy_id.as_str())
    );
    assert_eq!(
        edit(
            &operator,
            json!({"proxy_mode":"direct","proxy_id":proxy_id,"credentials":{"plan_type":"other"}})
        )
        .await
        .0,
        400
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT subscription_tier FROM upstream_account_data WHERE account_id=?"
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap(),
        "pro"
    );
    assert_eq!(edit(&operator, json!({"proxy_mode":"direct"})).await.0, 200);
    assert!(assignment().await.unwrap().is_none());
    let path = format!("{id}/schedulable");
    assert_eq!(
        post(&scoped, &path, json!({"schedulable":false,"priority":1}))
            .await
            .0,
        400
    );
    let (status, saved) = post(&scoped, &path, json!({"schedulable":false})).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"], json!({"id":id,"status":"active"}));
    assert_eq!(
        post(
            &full,
            "bulk-update",
            json!({"account_ids":[id],"group_ids":[]})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        post(&scoped, &path, json!({"schedulable":true})).await.0,
        404
    );
    let values: (i64, bool) = sqlx::query_as(
        "SELECT concurrency,schedulable FROM upstream_account_data WHERE account_id=?",
    )
    .bind(id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(values, (9, false));

    // A group editor can remove its own membership without dropping the other one.
    let hidden = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'other fixture group','openai')")
        .bind(&hidden)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(
            &full,
            "bulk-update",
            json!({"account_ids":[id],"group_ids":[group,hidden]})
        )
        .await
        .0,
        200
    );
    let editor = issue(
        json!({"rules":[{"permissions":["accounts.groups"],"group_ids":[group],
        "account_types":["apikey"],"platforms":["openai"]}]}),
    )
    .await;
    assert_eq!(edit(&editor, json!({"group_ids":[hidden]})).await.0, 403);
    let (status, saved) = edit(&editor, json!({"group_ids":[]})).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"], json!({"id":id,"status":"active"}));
    assert_eq!(edit(&editor, json!({"group_ids":[group]})).await.0, 404);
    let memberships: Vec<String> =
        sqlx::query_scalar("SELECT group_id FROM upstream_account_groups WHERE account_id=?")
            .bind(id)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(memberships, [hidden]);
}

#[tokio::test]
async fn scoped_clear_error_and_archive_check_action_on_current_resource() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let ids = records(&app, jwt, &["shared", "parent", "shadow"]).await;
    let [target, parent, shadow] = ids.as_slice() else {
        panic!("expected three accounts")
    };
    let group = "00000000-0000-7000-8000-000000000001";
    let other = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'archive fixture','openai')")
        .bind(&other)
        .execute(&db)
        .await
        .unwrap();
    for id in &ids {
        sqlx::query(
            "INSERT OR IGNORE INTO upstream_account_groups(account_id,group_id) VALUES(?,?)",
        )
        .bind(id)
        .bind(group)
        .execute(&db)
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(target)
        .bind(&other)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE upstream_accounts SET parent_account_id=?, quota_dimension='spark' WHERE id=?",
    )
    .bind(parent)
    .bind(shadow)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE upstream_account_data SET status='error',rate_limit_reset_at=1900000000 WHERE account_id=?")
        .bind(target).execute(&db).await.unwrap();
    let rule = |action: &str, g: &str| json!({"permissions":[action],"platforms":["openai"],"account_types":["apikey"],"group_ids":[g]});
    let recover =
        issue_admin_key(&app, jwt, json!({"rules":[rule("accounts.recover",group)]})).await;
    let delete = issue_admin_key(&app, jwt, json!({"rules":[rule("accounts.delete",group)]})).await;
    let mixed = issue_admin_key(
        &app,
        jwt,
        json!({"rules":[rule("accounts.read",group),rule("accounts.delete",&other)]}),
    )
    .await;
    let full = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    let call = async |key: &str, method: &str, id: &str| {
        let suffix = if method == "POST" { "/clear-error" } else { "" };
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/admin/accounts/{id}{suffix}"))
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        (
            res.status().as_u16(),
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 65536).await.unwrap())
                .unwrap(),
        )
    };
    assert_eq!(call(&recover, "DELETE", target).await.0, 403);
    assert_eq!(call(&delete, "POST", target).await.0, 403);
    let (code, hidden) = call(&mixed, "DELETE", parent).await;
    assert_eq!(code, 404);
    assert_eq!(hidden["message"], "账户不存在");
    for id in [parent, shadow] {
        assert_eq!(call(&recover, "POST", id).await.0, 403);
        assert_eq!(call(&delete, "DELETE", id).await.0, 403);
    }
    let (code, restored) = call(&recover, "POST", target).await;
    assert_eq!(code, 200);
    assert_eq!(restored["data"], json!({"id":target,"status":"active"}));
    let limit: Option<i64> = sqlx::query_scalar(
        "SELECT rate_limit_reset_at FROM upstream_account_data WHERE account_id=?",
    )
    .bind(target)
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(limit.is_none());
    sqlx::query("UPDATE upstream_account_data SET status='inactive' WHERE account_id=?")
        .bind(target)
        .execute(&db)
        .await
        .unwrap();
    let (code, archived) = call(&delete, "DELETE", target).await;
    assert_eq!(code, 200);
    assert_eq!(archived["data"], json!({"id":target,"status":"inactive"}));
    assert_eq!(call(&delete, "DELETE", target).await.0, 404);
    let groups: i64 =
        sqlx::query_scalar("SELECT count(*) FROM upstream_account_groups WHERE account_id=?")
            .bind(target)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(groups, 0);
    let (code, detail) = call(&full, "POST", parent).await;
    assert_eq!(code, 200);
    assert!(detail["data"]["name"].is_string());
    let (code, reply) = call(&full, "DELETE", parent).await;
    assert_eq!(code, 200);
    assert_eq!(reply["data"]["message"], "Account deleted successfully");
    let archived: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM upstream_accounts WHERE id IN (?,?,?) AND deleted_at IS NOT NULL",
    )
    .bind(target)
    .bind(parent)
    .bind(shadow)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(archived, 3);
}
