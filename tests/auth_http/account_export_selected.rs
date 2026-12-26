use super::*;

const DOWNLOAD: &str = "admin/accounts/data/export";
const IMPORT: &str = "admin/accounts/data";
const PREVIEW: &str = "admin/accounts/data/preflight";

fn generated() -> String {
    uuid::Uuid::now_v7().to_string()
}

async fn ids(db: &sqlx::SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE deleted_at IS NULL ORDER BY name")
        .fetch_all(db)
        .await
        .unwrap()
}

async fn selected(app: &Router, jwt: &str, format: &str, ids: &[String]) -> Value {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/{DOWNLOAD}"))
        .header("authorization", format!("Bearer {jwt}"))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"account_ids":ids,"format":format}).to_string(),
        ))
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let mut body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 128 * 1024).await.unwrap()).unwrap();
    body["data"].take()
}

#[tokio::test]
async fn original_selection_is_ordered_private_and_fail_closed() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str().unwrap();
    let b = login(&app, "b").await;
    let password = generated();
    let code = data_encoding::BASE32_NOPAD.encode(uuid::Uuid::now_v7().as_bytes());
    let backup = json!({"data":{"proxies":[],"accounts":[
        {"name":"a","type":"oauth","platform":"openai","credentials":{"login_username":"one@example.invalid","login_password":password,"login_totp_secret":code}},
        {"name":"b","type":"oauth","platform":"openai","credentials":{"email":"two@example.invalid","login_password":password}},
        {"name":"c","type":"oauth","platform":"openai","credentials":{"login_username":"three@example.invalid","login_password":format!("{password}----")}},
        {"name":"d","type":"apikey","platform":"openai","credentials":{"api_key":generated()}},
        {"name":"e","type":"oauth","platform":"openai","credentials":{"login_username":"five@example.invalid"}},
        {"name":"f","type":"oauth","platform":"openai","credentials":{"login_username":"six@example.invalid","login_password":format!("{password}\n")}}
    ]}});
    let result = api(&app, "POST", IMPORT, Some(backup), Some(jwt)).await;
    assert_eq!(result.1["data"]["account_created"], 6);
    let accounts = ids(&db).await;
    let order = [1, 0, 2, 3, 4, 5, 0].map(|n| accounts[n].clone());
    let file = selected(&app, jwt, "original", &order).await;
    assert_eq!(file["exported"], 2);
    assert_eq!(file["skipped"], 4);
    let expected = format!(
        "two@example.invalid----{password}----\r\none@example.invalid----{password}----{code}"
    );
    assert!(file["text"].as_str() == Some(expected.as_str()));
    let skipped = selected(&app, jwt, "original", &accounts[2..]).await;
    assert!(skipped["text"] == "" && skipped["exported"] == 0);
    let management = issue_admin_key(&app, Some(jwt), json!({"full_access":true})).await;
    for format in ["original", "config"] {
        let download = |body: Value, token| api(&app, "POST", DOWNLOAD, Some(body), token);
        let valid = json!({"format":format,"account_ids":[accounts[0]]});
        assert_eq!(download(valid.clone(), None).await.0, 401);
        assert_eq!(
            download(valid.clone(), b["access_token"].as_str()).await.0,
            403
        );
        let blocked =
            admin_key_request(&app, &management, "POST", DOWNLOAD, Some(valid.clone())).await;
        assert_eq!(blocked.0, 403);
        assert!(blocked.1.get("data").is_none());
        for body in [
            json!({"format":format,"account_ids":[]}),
            json!({"format":format,"account_ids":["bad"]}),
            json!({"format":format,"account_ids":[accounts[0]],"include_proxies":true}),
            json!({"format":"legacy","account_ids":[accounts[0]]}),
        ] {
            assert_eq!(download(body, Some(jwt)).await.0, 400);
        }
        let missing = download(
            json!({"format":format,"account_ids":[accounts[0],generated()]}),
            Some(jwt),
        )
        .await;
        assert_eq!(missing.0, 404);
        assert!(missing.1.get("data").is_none() && !missing.1.to_string().contains(&password));
        sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
            .execute(&db)
            .await
            .unwrap();
        let blocked = download(valid, Some(jwt)).await;
        assert_eq!(blocked.0, 403);
        assert_eq!(blocked.1["code"], "STEP_UP_TOTP_NOT_ENABLED");
        assert!(blocked.1.get("data").is_none());
        sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
            .execute(&db)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE upstream_accounts SET deleted_at=CURRENT_TIMESTAMP WHERE id=?")
        .bind(&accounts[1])
        .execute(&db)
        .await
        .unwrap();
    let stale = api(
        &app,
        "POST",
        DOWNLOAD,
        Some(json!({"format":"original","account_ids":order})),
        Some(jwt),
    )
    .await;
    assert_eq!(stale.0, 404);
    assert!(stale.1.get("data").is_none());
}

#[tokio::test]
async fn configuration_roundtrip_has_no_local_bindings_or_scheduling() {
    let (_src, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str().unwrap();
    let api_key = generated();
    let password = generated();
    let provider = generated();
    let proxy_secret = generated();
    let marker = generated();
    let source = json!({"data":{"proxies":[
        {"name":"test proxy","proxy_key":"local-only","protocol":"http","host":"proxy.invalid","port":8080,"username":"test","password":proxy_secret}
    ],"accounts":[
        {"name":"a","notes":"keep notes","type":"apikey","platform":"openai","proxy_key":"local-only","priority":49,
        "concurrency":77,"rate_multiplier":2.25,"expires_at":2000000000,
        "credentials":{"api_key":api_key,"base_url":"https://example.invalid/v1","model_mapping":{"source":"destination"},"local_context":marker},
        "extra":{"group_id":marker,"proxy_id":marker,"quota_limit":42,"temp_unschedulable_reason":marker}},
        {"name":"b","type":"oauth","platform":"openai","credentials":{"chatgpt_account_id":provider,"login_username":"user@example.invalid","login_password":password,"plan_type":"plus"},
        "extra":{"openai_compact_mode":"auto","codex_fingerprint_seed":marker,"priority":99}},
        {"name":"c","type":"apikey","platform":"openai","credentials":{"api_key":generated()}}
    ]}});
    let result = api(&app, "POST", IMPORT, Some(source), Some(jwt)).await;
    assert_eq!(result.1["data"]["account_created"], 3);
    let src_ids = ids(&db).await;
    let group = api(
        &app,
        "POST",
        "admin/groups",
        Some(json!({"platform":"openai","name":"local-only-group"})),
        Some(jwt),
    )
    .await;
    assert_eq!(group.0, 200);
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(&src_ids[0])
        .bind(group.1["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET schedulable=0,status='inactive',load_factor=33")
        .execute(&db)
        .await
        .unwrap();
    let config = selected(&app, jwt, "config", &src_ids[..2]).await;
    assert_eq!(config["type"], "easyapi-account-config");
    assert_eq!(config["version"], 1);
    assert_eq!(config["accounts"].as_array().unwrap().len(), 2);
    assert!(
        config
            .as_object()
            .unwrap()
            .keys()
            .all(|k| matches!(k.as_str(), "type" | "version" | "accounts"))
    );
    let raw = config.to_string();
    for s in [&marker, &proxy_secret, &src_ids[0], &src_ids[1]] {
        assert!(!raw.contains(s));
    }
    for s in [
        "local-only",
        "proxy",
        "group",
        "concurrency",
        "priority",
        "schedulable",
        "status",
        "load_factor",
        "rate_multiplier",
        "auto_pause",
        "quota",
        "updated_at",
    ] {
        assert!(!raw.contains(s), "unexpected {s}");
    }
    let first = &config["accounts"][0];
    assert!(
        first["name"] == "a" && first["notes"] == "keep notes" && first["expires_at"] == 2000000000
    );
    assert!(
        first["credentials"]["api_key"] == api_key
            && first["credentials"]["model_mapping"]["source"] == "destination"
    );
    assert!(config["accounts"][1]["credentials"]["chatgpt_account_id"] == provider);
    assert!(config["accounts"][1]["credentials"]["login_password"] == password);
    assert_eq!(
        config["accounts"][1]["extra"]["openai_compact_mode"],
        "auto"
    );

    let (_dest, dest, target) = fixture().await;
    let a2 = login(&dest, "a").await;
    let jwt2 = a2["access_token"].as_str().unwrap();
    let payload = json!({"data":config,"skip_default_group_bind":true});
    // A local-only credential setting gets dropped on export. It cannot make
    // the source look like a fresh account on re-import.
    let back = api(&app, "POST", IMPORT, Some(payload.clone()), Some(jwt)).await;
    assert_eq!(back.1["data"]["account_created"], 0);
    assert_eq!(back.1["data"]["account_failed"], 2);
    assert!(ids(&db).await == src_ids);
    let mut distinct = payload.clone();
    distinct["data"]["accounts"][0]["credentials"]["api_key"] = generated().into();
    let different = api(&app, "POST", IMPORT, Some(distinct), Some(jwt)).await;
    assert_eq!(different.1["data"]["account_created"], 1);
    assert_eq!(different.1["data"]["account_failed"], 1);
    let preview = api(&dest, "POST", PREVIEW, Some(payload.clone()), Some(jwt2)).await;
    assert_eq!(preview.0, 200);
    assert_eq!(preview.1["data"]["result"]["account_created"], 2);
    assert!(ids(&target).await.is_empty());
    let imported = api(&dest, "POST", IMPORT, Some(payload.clone()), Some(jwt2)).await;
    assert_eq!(imported.1["data"]["account_created"], 2);
    assert_eq!(imported.1["data"]["proxy_created"], 0);
    let dest_ids = ids(&target).await;
    assert_eq!(dest_ids.len(), 2);
    assert!(!dest_ids.iter().any(|id| src_ids.contains(id)));
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM upstream_account_data d JOIN upstream_accounts a ON a.id=d.account_id
        WHERE a.proxy_id IS NULL AND NOT EXISTS(SELECT 1 FROM upstream_account_groups g WHERE g.account_id=a.id)
        AND d.priority=1 AND d.concurrency=10 AND d.status='active' AND d.schedulable=1 AND d.load_factor IS NULL AND d.rate_units=10000")
        .fetch_one(&target).await.unwrap();
    assert_eq!(count, 2);
    let exported = selected(&dest, jwt2, "config", &dest_ids).await;
    assert!(
        exported == config,
        "portable fields changed after importing"
    );
    let replay = api(&dest, "POST", IMPORT, Some(payload.clone()), Some(jwt2)).await;
    assert_eq!(replay.0, 200);
    assert_eq!(ids(&target).await.len(), 2);

    let mut changed = payload;
    changed["data"]["accounts"][0]["name"] = "rename".into();
    let duplicate = api(&dest, "POST", IMPORT, Some(changed), Some(jwt2)).await;
    assert_eq!(duplicate.1["data"]["account_created"], 0);
    assert_eq!(duplicate.1["data"]["account_failed"], 2);
    assert!(ids(&target).await == dest_ids);
    assert!(!duplicate.1.to_string().contains(&password));
}

#[tokio::test]
async fn portable_files_reject_incompatible_headers_and_report_bad_rows_safely() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let secret = generated();
    let row =
        json!({"name":"one","type":"apikey","platform":"openai","credentials":{"api_key":secret}});
    let mut file = json!({"type":"easyapi-account-config","version":1,"accounts":[row,row,
        {"name":"bad","type":"apikey","platform":"openai","credentials":{"base_url":"https://example.invalid"}},
        {"name":"wrong provider","type":"oauth","platform":"other","credentials":{"login_password":secret}},
        {"name":"linked","type":"apikey","platform":"openai","proxy_key":secret,"credentials":{"api_key":generated()}}]});
    let post = |data: Value| api(&app, "POST", IMPORT, Some(json!({"data":data})), jwt);
    for (name, value) in [
        ("version", json!(2)),
        ("type", json!("other")),
        ("proxies", json!([])),
        ("accounts", json!([])),
    ] {
        let mut invalid = file.clone();
        invalid[name] = value;
        assert_eq!(post(invalid).await.0, 400);
    }
    assert!(ids(&db).await.is_empty());
    file["accounts"][0]["priority"] = 700.into();
    file["accounts"][0]["schedulable"] = false.into();
    let result = post(file).await;
    assert_eq!(result.0, 200);
    assert_eq!(result.1["data"]["account_created"], 1);
    assert_eq!(result.1["data"]["account_failed"], 4);
    assert_eq!(result.1["data"]["errors"][0]["name"], "#2");
    assert!(!result.1.to_string().contains(&secret));
    assert_eq!(ids(&db).await.len(), 1);
}

#[tokio::test]
async fn portable_write_failure_rolls_back_rows_and_receipts() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let item = |name| json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":generated()}});
    let payload = json!({"data":{"type":"easyapi-account-config","version":1,"accounts":[item("first"),item("interrupt")]}});
    sqlx::query(
        "CREATE TRIGGER stop_import BEFORE INSERT ON upstream_accounts
        WHEN NEW.name='interrupt' BEGIN SELECT RAISE(ABORT,'simulated storage failure'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    let failed = api(&app, "POST", IMPORT, Some(payload.clone()), jwt).await;
    assert_eq!(failed.0, 503);
    assert!(failed.1.get("data").is_none());
    assert!(ids(&db).await.is_empty());
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM account_import_receipts")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(receipts, 0);
    sqlx::query("DROP TRIGGER stop_import")
        .execute(&db)
        .await
        .unwrap();
    let retry = api(&app, "POST", IMPORT, Some(payload), jwt).await;
    assert_eq!(retry.1["data"]["account_created"], 2);
    assert_eq!(ids(&db).await.len(), 2);
}
