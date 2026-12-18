use super::*;
use axum::http::HeaderMap;
const SOURCE: &str = "00000000-0000-7000-8000-000000000001";

pub(super) async fn duplicate(
    app: &Router,
    id: &str,
    jwt: Option<&str>,
    key: Option<&str>,
) -> (u16, HeaderMap, Value) {
    let mut req = Request::post(format!("/api/v1/admin/groups/{id}/duplicate"));
    if let Some(t) = jwt {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(k) = key {
        req = req.header("idempotency-key", k);
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = res.into_parts();
    (
        parts.status.as_u16(),
        parts.headers,
        serde_json::from_slice(&to_bytes(body, 256 * 1024).await.unwrap()).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn duplicate_config_bindings_and_outbox_commit_atomically() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let token = a["access_token"].as_str();
    assert_eq!(duplicate(&app, "bad", token, None).await.0, 400);
    sqlx::query("UPDATE groups SET platform='openai',sort_order=17,default_validity_days=91,i18n=?,config=?,admin_config=json_set(admin_config,'$.model_pricing',json(?),'$.codex_models_manifest_config',json(?)) WHERE id=?")
        .bind(r#"{"en":{"name":"A","description":"desc"},"fr":{"name":"B"}}"#).bind(r#"{"long_context_pricing_enabled":true,"require_oauth_only":true,"daily_limit_usd":1.23456789,"max_reasoning_effort":"Extra-High","max_reasoning_effort_over_limit":"DENY","reasoning_effort_mappings":[{"from":"None","to":"HIGH","model":" demo "}]}"#).bind(r#"[{"models":["model"],"input_price":0.00000000125}]"#).bind(r#"{"enabled":true,"account_ids":["a1"]}"#).bind(SOURCE).execute(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type,deleted_at) VALUES ('a1','one','openai','oauth',NULL),('a2','two','openai','apikey',NULL),('a3','three','openai','oauth',1); INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status) SELECT id,zeroblob(48),zeroblob(32),id,0,2,9,10000,0,'inactive' FROM upstream_accounts; INSERT INTO upstream_account_groups(account_id,group_id,priority) SELECT id,'00000000-0000-7000-8000-000000000001',37 FROM upstream_accounts; INSERT INTO user_allowed_groups(user_id,group_id) VALUES('b','00000000-0000-7000-8000-000000000001')").execute(&db).await.unwrap();
    let (s, _, v) = duplicate(&app, SOURCE, token, Some("config")).await;
    assert_eq!(s, 200, "{v}");
    let g = &v["data"];
    let id = g["id"].as_str().unwrap();
    for (k, v) in [
        ("name", json!("default (Copy)")),
        ("status", json!("inactive")),
        ("sort_order", json!(17)),
        ("i18n", json!({"en":{"description":"desc"}})),
        ("long_context_pricing_enabled", json!(false)),
        ("model_pricing", Value::Null),
        ("codex_models_manifest_config", json!({"enabled":false})),
        ("daily_limit_usd", json!(1.23456789)),
        ("max_reasoning_effort", json!("xhigh")),
        ("max_reasoning_effort_over_limit", json!("deny")),
        (
            "reasoning_effort_mappings",
            json!([{"from":"none","to":"high","match_type":"exact","model":"demo"}]),
        ),
        ("account_count", json!(1)),
    ] {
        assert_eq!(g[k], v, "{k}");
    }
    assert!(g.get("duplicate_operation_id").is_none());
    assert!(g.get("active_account_count").is_none());
    assert_eq!(
        sqlx::query_as::<_, (String, i64)>(
            "SELECT account_id,priority FROM upstream_account_groups WHERE group_id=?"
        )
        .bind(id)
        .fetch_all(&db)
        .await
        .unwrap(),
        [("a1".into(), 37)]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT default_validity_days FROM groups WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap(),
        91
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_allowed_groups WHERE group_id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT group_id FROM group_scheduler_events WHERE event_type='group_changed'"
        )
        .fetch_all(&db)
        .await
        .unwrap(),
        [id]
    );
    let before = api(&app, "GET", &format!("admin/groups/{SOURCE}"), None, token)
        .await
        .1;
    sqlx::raw_sql("CREATE TRIGGER fail_event BEFORE INSERT ON group_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_ne!(duplicate(&app, SOURCE, token, Some("fail")).await.0, 200);
    let (s, _, e) = duplicate(&app, SOURCE, token, Some("fail")).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (409, Some("IDEMPOTENCY_RETRY_BACKOFF"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM groups")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_account_groups")
            .fetch_one(&db)
            .await
            .unwrap(),
        4
    );
    assert_eq!(
        before,
        api(&app, "GET", &format!("admin/groups/{SOURCE}"), None, token)
            .await
            .1
    );
}

#[tokio::test]
async fn duplicate_replays_original_response_and_recovers_after_expiry() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    let (one, two) = tokio::join!(
        duplicate(&app, SOURCE, t, Some("retry")),
        duplicate(&app, SOURCE, t, Some("retry"))
    );
    assert_eq!((one.0, two.0), (200, 200));
    assert_eq!(one.2, two.2);
    assert_ne!(
        one.1.contains_key("x-idempotency-replayed"),
        two.1.contains_key("x-idempotency-replayed")
    );
    let id = one.2["data"]["id"].as_str().unwrap();
    sqlx::query("UPDATE groups SET description='modified' WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(duplicate(&app, SOURCE, t, Some("retry")).await.2, one.2);
    let (s, _, e) = duplicate(&app, id, t, Some("retry")).await;
    assert_eq!(s, 409);
    assert_eq!(e["reason"], "IDEMPOTENCY_KEY_CONFLICT");
    sqlx::query("UPDATE group_duplicate_receipts SET expires_at=0")
        .execute(&db)
        .await
        .unwrap();
    let (s, h, v) = duplicate(&app, SOURCE, t, Some("retry")).await;
    assert_eq!(s, 200);
    assert!(!h.contains_key("x-idempotency-replayed"));
    assert_eq!(v["data"]["id"], id);
    assert_eq!(v["data"]["description"], "modified");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM group_scheduler_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn duplicate_auth_names_and_no_key_mode() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    let b = login(&app, "b").await;
    assert_eq!(duplicate(&app, SOURCE, None, None).await.0, 401);
    assert_eq!(
        duplicate(&app, SOURCE, b["access_token"].as_str(), None)
            .await
            .0,
        403
    );
    assert_eq!(
        duplicate(&app, SOURCE, t, Some("bad key")).await.2["reason"],
        "IDEMPOTENCY_KEY_INVALID"
    );
    sqlx::query("UPDATE groups SET name=?")
        .bind("组".repeat(32))
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(duplicate(&app, SOURCE, t, None).await.0, 500);
    let name = "A".repeat(100);
    sqlx::query("UPDATE groups SET name=?")
        .bind(&name)
        .execute(&db)
        .await
        .unwrap();
    for (n, suffix) in [(93, " (Copy)"), (91, " (Copy 2)")] {
        let (s, _, v) = duplicate(&app, SOURCE, t, None).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"]["name"], format!("{}{suffix}", "A".repeat(n)));
    }
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id=?")
        .bind(SOURCE)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        duplicate(&app, SOURCE, t, None).await.2["reason"],
        "GROUP_NOT_FOUND"
    );
}

#[tokio::test]
async fn duplicate_receipt_redacts_nested_keys_and_rechecks_actor() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    sqlx::query("UPDATE groups SET model_forwarding=? WHERE id=?")
        .bind(r#"{" Code ":"fixture-route","normal":"visible"}"#)
        .bind(SOURCE)
        .execute(&db)
        .await
        .unwrap();
    let (s, _, first) = duplicate(&app, SOURCE, t, Some("cache-check")).await;
    assert_eq!(s, 200);
    assert_eq!(first["data"]["model_forwarding"][" Code "], "fixture-route");
    let stored: String = sqlx::query_scalar("SELECT response FROM group_duplicate_receipts")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!stored.contains("fixture-route"));
    let (s, h, replay) = duplicate(&app, SOURCE, t, Some("cache-check")).await;
    assert_eq!(s, 200);
    assert!(h.contains_key("x-idempotency-replayed"));
    assert_eq!(
        replay["data"]["model_forwarding"],
        json!({" Code ":"***","normal":"visible"})
    );
    sqlx::query("UPDATE users SET role='admin' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let b = login(&app, "b").await;
    let (s, _, e) = duplicate(
        &app,
        SOURCE,
        b["access_token"].as_str(),
        Some("cache-check"),
    )
    .await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (409, Some("IDEMPOTENCY_KEY_CONFLICT"))
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(duplicate(&app, SOURCE, t, Some("cache-check")).await.0, 401);
}

#[tokio::test]
async fn oversized_receipt_recovers_without_a_second_copy() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    sqlx::query("UPDATE groups SET description=? WHERE id=?")
        .bind("x".repeat(65536))
        .bind(SOURCE)
        .execute(&db)
        .await
        .unwrap();
    let (s, _, first) = duplicate(&app, SOURCE, t, Some("large")).await;
    assert_eq!(s, 200);
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT response IS NULL FROM group_duplicate_receipts")
            .fetch_one(&db)
            .await
            .unwrap()
    );
    let (s, h, again) = duplicate(&app, SOURCE, t, Some("large")).await;
    assert_eq!(s, 200);
    assert_eq!(first, again);
    assert!(h.contains_key("x-idempotency-recovered"));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM group_scheduler_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn full_access_keys_copy_live_groups_in_separate_replay_namespaces() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    sqlx::query("UPDATE groups SET platform='openai', config=json_set(config,'$.allow_live',json('true')) WHERE id=?").bind(SOURCE).execute(&db).await.unwrap();
    let mut copies = Vec::new();
    for (i, full) in [false, true, true].into_iter().enumerate() {
        let policy = if full {
            json!({"full_access":true})
        } else {
            json!({"global_permissions":["groups.read"]})
        };
        let (status,issued) = api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":format!("group fixture {i}"),"enabled":true,"confirm_full_access":full,"policy":policy})),admin["access_token"].as_str()).await;
        assert_eq!(status, 200);
        let key = issued["data"]["key"].as_str().unwrap();
        let req = Request::get("/api/v1/admin/groups/live-capability")
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            if full { 200 } else { 403 }
        );
        let mut first = Value::Null;
        for retry in [false, true] {
            let request = Request::post(format!("/api/v1/admin/groups/{SOURCE}/duplicate"))
                .header("idempotency-key", "same-group-retry")
                .header("x-api-key", key)
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            if !full {
                assert_eq!(response.status().as_u16(), 403);
                break;
            }
            assert_eq!(response.status().as_u16(), 200);
            assert_eq!(
                response.headers().contains_key("x-idempotency-replayed"),
                retry
            );
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 262144).await.unwrap())
                    .unwrap();
            assert_eq!(body["data"]["allow_live"], true);
            assert_eq!(body["data"]["status"], "inactive");
            if retry {
                assert_eq!(body["data"]["id"], first);
            } else {
                first = body["data"]["id"].clone();
                copies.push(first.clone());
            }
        }
    }
    assert_eq!(copies.len(), 2);
    assert_ne!(copies[0], copies[1]);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn migrated_duplicate_success_replays_even_after_the_group_has_been_removed() {
    use sha2::{Digest, Sha256};
    let (dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let key = "previous-copy";
    let scope = "admin.groups.duplicate";
    let key_hash = hex::encode(Sha256::digest(key));
    let fp = hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/groups/:id/duplicate\nadmin:a\n{{\"group_id\":\"{SOURCE}\"}}"
    )));
    let snapshot = json!({"id":uuid::Uuid::now_v7().to_string(),"name":"fixture (Copy)","platform":"openai","status":"inactive","allow_live":true});
    let blob = store
        .protect_group_duplicate_receipt(scope, &key_hash, &fp, &snapshot.to_string())
        .unwrap()
        .unwrap();
    sqlx::query("INSERT INTO legacy_group_duplicate_receipts(scope,key_hash,fingerprint,status,expires_us,envelope) VALUES(?,?,?,'succeeded',4102444800000000,?)")
        .bind(scope).bind(key_hash).bind(fp).bind(blob).execute(&db).await.unwrap();
    let jwt = session["access_token"].as_str();
    let (status, headers, reply) = duplicate(&app, SOURCE, jwt, Some(key)).await;
    assert_eq!(status, 200);
    assert_eq!(headers["x-idempotency-replayed"], "true");
    assert_eq!(reply["data"], snapshot);
    let (status, _, reply) =
        duplicate(&app, &uuid::Uuid::now_v7().to_string(), jwt, Some(key)).await;
    assert_eq!(status, 409);
    assert_eq!(reply["reason"], "IDEMPOTENCY_KEY_CONFLICT");
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM groups WHERE duplicate_operation_id IS NOT NULL")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(count, 0);
}
