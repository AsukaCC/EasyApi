use super::*;

#[tokio::test]
async fn import_accepts_null_numeric_defaults_and_reports_invalid_rows_in_order() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let valid = json!({"name":format!("{}a", "测".repeat(33)),"platform":"openai","type":"apikey","credentials":{"api_key":"synthetic-import-only"},"priority":null,"concurrency":null});
    let mut rows = vec![valid.clone()];
    let invalid = [
        ("name", Value::Null, "account name is required"),
        ("name", json!("测".repeat(34)), "invalid account name"),
        ("name", json!("prefix\0suffix"), "invalid account name"),
        ("platform", json!(" "), "account platform is required"),
        ("type", Value::Null, "account type is required"),
        (
            "credentials",
            Value::Null,
            "account credentials is required",
        ),
        (
            "extra",
            json!({"request_integrity_mode":true}),
            "请求完整性模式必须为关闭、仅观察或严格拦截",
        ),
        ("priority", json!(-1), "priority must be >= 0"),
        ("concurrency", json!(-1), "concurrency must be >= 0"),
        ("rate_multiplier", json!(-1), "rate_multiplier must be >= 0"),
    ];
    for (field, value, _) in &invalid {
        let mut row = valid.clone();
        row[field] = value.clone();
        rows.push(row);
    }
    rows.push(json!({}));
    let body = json!({"data":{"proxies":[],"accounts":rows}});
    for _ in 0..2 {
        let (status, reply) = api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(body.clone()),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let outcome = &reply["data"];
        assert_eq!(outcome["account_created"], 1);
        assert_eq!(outcome["account_failed"], invalid.len() + 1);
        for (i, msg) in invalid
            .iter()
            .map(|v| v.2)
            .chain(["account name is required"])
            .enumerate()
        {
            assert_eq!(
                outcome["errors"][i],
                json!({"kind":"account","name":format!("#{}",i+2),"message":msg})
            );
        }
    }
    let stored: Vec<(i64, i64)> =
        sqlx::query_as("SELECT concurrency,priority FROM upstream_account_data")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(stored, [(16, 0)]);
}

#[tokio::test]
async fn stream_timeout_settings_validate_writes_and_normalize_imported_limits() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let path = "admin/settings/stream-timeout";
    let jwt = a["access_token"].as_str();
    let get = async || api(&app, "GET", path, None, jwt).await.1["data"].clone();
    let write = async |v| api(&app, "PUT", path, Some(v), jwt).await;
    let defaults = json!({"enabled":false,"action":"temp_unsched","temp_unsched_minutes":5,"threshold_count":3,"threshold_window_minutes":10});
    assert_eq!(
        api(&app, "GET", path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(get().await, defaults);
    let cfg = json!({"enabled":true,"action":"error","temp_unsched_minutes":60,"threshold_count":10,"threshold_window_minutes":1});
    assert_eq!(write(cfg.clone()).await.1["data"], cfg);
    for (key, value, message) in [
        (
            "temp_unsched_minutes",
            json!(61),
            "temp_unsched_minutes must be between 1-60",
        ),
        (
            "threshold_count",
            json!(0),
            "threshold_count must be between 1-10",
        ),
        (
            "threshold_window_minutes",
            json!(0),
            "threshold_window_minutes must be between 1-60",
        ),
        ("action", json!("other"), "invalid action: other"),
    ] {
        let mut bad = cfg.clone();
        bad["enabled"] = false.into();
        bad[key] = value;
        let (status, response) = write(bad).await;
        assert_eq!(status, 400);
        assert_eq!(response["message"], message);
        assert_eq!(get().await, cfg);
    }
    for (raw, expected) in [
        (
            r#"{"threshold_count":99,"action":"unknown","temp_unsched_minutes":-9}"#,
            json!({"enabled":false,"action":"temp_unsched","temp_unsched_minutes":1,"threshold_count":10,"threshold_window_minutes":1}),
        ),
        ("{", defaults),
    ] {
        sqlx::query("UPDATE panel_settings SET stream_timeout_settings=?")
            .bind(raw)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(get().await, expected);
    }
}

#[tokio::test]
async fn fast_policy_settings_preserve_imported_rules_until_explicitly_replaced() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings";
    let key = "openai_fast_policy_settings";
    let policy = json!({"rules":[{"action":"block","scope":"all","service_tier":"priority","user_ids":["b"]}]});
    sqlx::query("UPDATE panel_settings SET openai_fast_policy_settings=?")
        .bind(policy.to_string())
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"][key],
        policy
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            path,
            Some(json!({key: { "rules":[] }})),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"].get(key),
        None
    );
    for patch in [json!({key:null}), json!({"openai_ttft_mode":"semantic"})] {
        assert_eq!(
            api(&app, "PUT", path, Some(patch), jwt).await.1["data"][key],
            policy
        );
    }
    let (status,bad)=api(&app,"PUT",path,Some(json!({key:{"rules":[{"action":"pass","scope":"all","model_whitelist":[null]}]},"openai_ttft_mode":"visible"})),jwt).await;
    assert_eq!(status, 400);
    assert_eq!(
        bad["message"],
        "rule[0]: model_whitelist[0] cannot be empty"
    );
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"]["openai_ttft_mode"],
        "semantic"
    );
    assert_eq!(
        api(&app, "PUT", path, Some(json!({key: {"rules":null}})), jwt)
            .await
            .1["data"][key],
        json!({"rules":[]})
    );
    sqlx::query("UPDATE panel_settings SET openai_fast_policy_settings='{'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"][key],
        json!({"rules":[]})
    );
}

#[tokio::test]
async fn gateway_ttft_mode_normalizes_and_rejects_invalid_batch_atomically() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/settings";
    let read = async || api(&app, "GET", path, None, jwt).await.1["data"].clone();
    let write = async |value| api(&app, "PUT", path, Some(value), jwt).await;
    assert_eq!(read().await["openai_ttft_mode"], "visible");
    assert_eq!(
        write(json!({"openai_ttft_mode":" SeMaNtIc ","allow_ungrouped_key_scheduling":true}))
            .await
            .1["data"]["openai_ttft_mode"],
        "semantic"
    );
    let invalid =
        write(json!({"openai_ttft_mode":"unknown","allow_ungrouped_key_scheduling":false})).await;
    assert_eq!(invalid.0, 500);
    assert_eq!(invalid.1["message"], "internal error");
    let saved = read().await;
    assert_eq!(saved["openai_ttft_mode"], "semantic");
    assert_eq!(saved["allow_ungrouped_key_scheduling"], true);
    assert_eq!(
        write(json!({"openai_ttft_mode":null})).await.1["data"]["openai_ttft_mode"],
        "semantic"
    );
    assert_eq!(
        write(json!({"openai_ttft_mode":""})).await.1["data"]["openai_ttft_mode"],
        "visible"
    );
    sqlx::query("UPDATE panel_settings SET openai_ttft_mode='legacy-unknown'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await["openai_ttft_mode"], "visible");
}

#[tokio::test]
async fn rectifier_settings_preserve_defaults_and_validate_api_key_patterns() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let path = "admin/settings/rectifier";
    let jwt = admin["access_token"].as_str();
    let write = async |v| api(&app, "PUT", path, Some(v), jwt).await;
    assert_eq!(
        api(&app, "GET", path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"],
        json!({"enabled":true,"thinking_signature_enabled":true,"thinking_budget_enabled":true,"apikey_signature_enabled":false,"apikey_signature_patterns":[]})
    );
    let saved=write(json!({"enabled":true,"apikey_signature_enabled":true,"apikey_signature_patterns":[" first "," ",null,"first"]})).await;
    assert_eq!(
        saved.1["data"]["apikey_signature_patterns"],
        json!(["first", "first"])
    );
    assert_eq!(saved.1["data"]["thinking_signature_enabled"], false);
    for invalid in [json!(vec![""; 51]), json!(["界".repeat(167)])] {
        assert_eq!(
            write(json!({"apikey_signature_patterns":invalid})).await.0,
            400
        );
    }
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"],
        saved.1["data"]
    );
}

#[tokio::test]
async fn beta_policy_preserves_rule_order_and_distinguishes_empty_from_missing() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let jwt = a["access_token"].as_str();
    let path = "admin/settings/beta-policy";
    let read = async || api(&app, "GET", path, None, jwt).await.1["data"].clone();
    let write = async |body| api(&app, "PUT", path, Some(body), jwt).await;
    assert_eq!(
        api(&app, "GET", path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let defaults = read().await;
    assert_eq!(defaults["rules"][0]["beta_token"], "fast-mode-2026-02-01");
    assert_eq!(defaults["rules"][1]["fallback_action"], "filter");
    let first = json!({"beta_token":"custom","action":"pass","scope":"all","model_whitelist":[" model-* "],"fallback_action":"block"});
    let second = json!({"beta_token":"custom","action":"filter","scope":"oauth"});
    let mut rules = json!({"rules":[first,second]});
    let saved = write(rules.clone()).await;
    rules["rules"][0]["model_whitelist"][0] = json!("model-*");
    assert_eq!(saved.1["data"], rules);
    assert_eq!(read().await, rules);
    let mut invalid = rules.clone();
    invalid["rules"][1]["action"] = json!("deny");
    let err = write(invalid).await;
    assert_eq!(err.0, 400);
    assert_eq!(err.1["message"], r#"rule[1]: invalid action "deny""#);
    assert_eq!(read().await, rules);
    assert_eq!(
        write(json!({"rules":null})).await.1["data"],
        json!({"rules":[]})
    );
    assert_eq!(read().await, json!({"rules":[]}));
    sqlx::query("UPDATE panel_settings SET beta_policy_settings='{'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await, defaults);
}

#[tokio::test]
async fn image_tool_cooldown_rejects_invalid_writes_and_defaults_invalid_imports() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let jwt = a["access_token"].as_str();
    let path = "admin/settings/openai-images-oauth-unavailable-cooldown";
    assert_eq!(
        api(&app, "GET", path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let read = async || api(&app, "GET", path, None, jwt).await.1["data"].clone();
    assert_eq!(read().await, json!({"cooldown_minutes":30}));
    for value in [1, 120] {
        let cfg = json!({"cooldown_minutes":value});
        assert_eq!(
            api(&app, "PUT", path, Some(cfg.clone()), jwt).await.1["data"],
            cfg
        );
        assert_eq!(read().await, cfg);
    }
    for body in [
        json!({}),
        json!({"cooldown_minutes":121}),
        json!({"cooldown_minutes":0}),
    ] {
        let (result, response) = api(&app, "PUT", path, Some(body), jwt).await;
        assert_eq!(result, 400);
        assert_eq!(
            response["message"],
            "cooldown_minutes must be between 1-120"
        );
        assert_eq!(read().await, json!({"cooldown_minutes":120}));
    }
    sqlx::query("UPDATE panel_settings SET openai_images_oauth_unavailable_cooldown_settings=?")
        .bind(r#"{"cooldown_minutes":121}"#)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read().await, json!({"cooldown_minutes":30}));
}

#[tokio::test]
async fn overload_cooldown_settings_are_independent_from_429() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let jwt = a["access_token"].as_str();
    let path = "admin/settings/overload-cooldown";
    let get = async || api(&app, "GET", path, None, jwt).await.1["data"].clone();
    let put = async |value: Value| api(&app, "PUT", path, Some(value), jwt).await;
    assert_eq!(
        api(&app, "GET", path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(get().await, json!({"enabled":true,"cooldown_minutes":10}));
    sqlx::query("UPDATE panel_settings SET overload_cooldown_settings=?")
        .bind(r#"{"enabled":true,"cooldown_minutes":999}"#)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get().await["cooldown_minutes"], 120);
    assert_eq!(
        put(json!({"enabled":true,"cooldown_minutes":121})).await.0,
        400
    );
    assert_eq!(get().await["cooldown_minutes"], 120);
    assert_eq!(
        put(json!({"enabled":false})).await.1["data"],
        json!({"enabled":false,"cooldown_minutes":10})
    );
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/settings/rate-limit-429-cooldown",
            None,
            jwt
        )
        .await
        .1["data"],
        json!({"enabled":true,"cooldown_seconds":5})
    );
}

#[tokio::test]
async fn fallback_cooldown_settings_validate_and_roundtrip() {
    let (_dir, app, _) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let path = "admin/settings/rate-limit-429-cooldown";
    let jwt = a["access_token"].as_str();
    let put = async |body: Value| api(&app, "PUT", path, Some(body), jwt).await;
    assert_eq!(
        api(&app, "GET", path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"],
        json!({"enabled":true,"cooldown_seconds":5})
    );
    let cfg = json!({"enabled":true,"cooldown_seconds":21});
    assert_eq!(put(cfg.clone()).await.1["data"], cfg);
    assert_eq!(
        put(json!({"enabled":true,"cooldown_seconds":7201})).await.0,
        400
    );
    assert_eq!(api(&app, "GET", path, None, jwt).await.1["data"], cfg);
    assert_eq!(
        put(json!({"enabled":false})).await.1["data"],
        json!({"enabled":false,"cooldown_seconds":5})
    );
}

#[tokio::test]
async fn archived_relay_and_cache_settings_cannot_be_edited() {
    for kind in ["oauth", "setup-token", "apikey"] {
        check_archive_edit("anthropic",kind,json!({"cache_ttl_override_enabled":true,"cache_ttl_override_target":"1h","custom_base_url_enabled":true,"custom_base_url":"https://relay.example.test/first"}),json!({"extra":{"cache_ttl_override_enabled":false,"custom_base_url_enabled":false}})).await;
    }
}

pub(super) async fn archive_row(
    app: &Router,
    db: &sqlx::SqlitePool,
    jwt: Option<&str>,
    row: Value,
) -> String {
    let (code, result) = api(
        app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":[],"accounts":[row]}})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["account_created"], 1);
    sqlx::query_scalar(
        "SELECT id FROM upstream_accounts WHERE name=? AND platform=? ORDER BY rowid DESC LIMIT 1",
    )
    .bind(row["name"].as_str().unwrap())
    .bind(row["platform"].as_str().unwrap())
    .fetch_one(db)
    .await
    .unwrap()
}

async fn check_archive_edit(platform: &str, kind: &str, extra: Value, patch: Value) {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let mut credentials = json!({"api_protocol":"responses"});
    credentials[if kind == "apikey" {
        "api_key"
    } else {
        "access_token"
    }] = json!(uuid::Uuid::now_v7());
    let row = json!({"name":"archived","platform":platform,"type":kind,"credentials":credentials,"extra":extra});
    assert_eq!(api(&app, "POST", LIST, Some(row.clone()), jwt).await.0, 400);
    let id = archive_row(&app, &db, jwt, row).await;
    let export = format!("{DATA}?ids={id}");
    let (code, before) = api(&app, "GET", &export, None, jwt).await;
    assert_eq!(code, 200);
    let original = &before["data"]["accounts"][0];
    assert!(original["credentials"] == credentials);
    for (k, v) in extra.as_object().unwrap() {
        assert!(original["extra"][k] == *v);
    }
    assert_eq!(
        api(&app, "GET", LIST, None, jwt).await.1["data"]["total"],
        0
    );
    let path = format!("{LIST}/{id}");
    assert_eq!(api(&app, "PUT", &path, Some(patch), jwt).await.0, 404);
    let after = api(&app, "GET", &export, None, jwt).await.1;
    assert!(before["data"]["accounts"] == after["data"]["accounts"]);
}

#[tokio::test]
async fn archived_capacity_limits_preserve_private_extra() {
    check_archive_edit(
        "anthropic",
        "oauth",
        json!({"max_sessions":4,"session_idle_timeout_minutes":15,"private_extra":{"hidden":true}}),
        json!({"extra":{"max_sessions":7}}),
    )
    .await;
}

#[tokio::test]
async fn account_window_cost_is_scoped_to_anthropic_capacity_controls() {
    for (kind, limit) in [("oauth", "7.25"), ("setup-token", "0"), ("apikey", "7.25")] {
        check_archive_edit(
            "anthropic",
            kind,
            json!({"window_cost_limit":limit}),
            json!({"extra":{"window_cost_limit":1}}),
        )
        .await;
    }
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let (status,row)=api(&app,"POST",LIST,Some(json!({"name":"native","platform":"openai","type":"apikey","credentials":{},"extra":{"window_cost_limit":7.25}})),jwt).await;
    assert_eq!(status, 200);
    for item in [
        &row["data"],
        &api(&app, "GET", LIST, None, jwt).await.1["data"]["items"][0],
    ] {
        assert!(item.get("current_window_cost").is_none());
        assert!(item.get("window_cost_limit").is_none());
    }
}

#[tokio::test]
async fn account_list_poll_checks_permissions_query_and_current_page() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let admin = admin["access_token"].as_str().unwrap();
    let poll = async |query: &str, tag: &str, token: &str| {
        app.clone()
            .oneshot(
                Request::get(format!("/api/v1/{LIST}{query}"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("if-none-match", tag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    };
    let initial = poll("", "\"stale\"", admin).await;
    assert_eq!(initial.status(), 200);
    assert!(initial.headers().get_all("vary").iter().any(|v| {
        v.to_str()
            .unwrap()
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case("if-none-match"))
    }));
    let tag = initial.headers()["etag"].to_str().unwrap();
    let same = poll("?page=1&lite=off", &format!("\"old\", W/{tag}"), admin).await;
    assert_eq!(same.status(), 304);
    assert_eq!(same.headers()["etag"], tag);
    assert!(
        axum::body::to_bytes(same.into_body(), 1024)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(poll("?lite=on", tag, admin).await.status(), 200);
    assert_eq!(poll("?search=missing", tag, admin).await.status(), 200);
    assert_eq!(poll("", "*", admin).await.status(), 304);
    assert_eq!(
        poll("", "*", member["access_token"].as_str().unwrap())
            .await
            .status(),
        403
    );
    let (status, _) = api(&app, "POST", LIST, Some(json!({"name":"polled","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}})), Some(admin)).await;
    assert_eq!(status, 200);
    let changed = poll("", tag, admin).await;
    assert_eq!(changed.status(), 200);
    assert_ne!(changed.headers()["etag"], tag);
    let body = axum::body::to_bytes(changed.into_body(), 1 << 20)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["data"]["items"][0]["current_concurrency"], 0);
}

#[tokio::test]
async fn privacy_filter_scopes_list_count_and_bulk_targets() {
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let mut ids = Vec::new();
    for (name, extra) in [
        ("missing", json!({})),
        ("empty", json!({"privacy_mode":""})),
        ("null", json!({"privacy_mode":null})),
        ("off", json!({"privacy_mode":"training_off"})),
    ] {
        let (status, row)=api(&app,"POST",LIST,Some(json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()},"extra":extra})),jwt).await;
        assert_eq!(status, 200);
        ids.push(row["data"]["id"].as_str().unwrap().to_owned());
    }
    let (status, page) = api(
        &app,
        "GET",
        &format!("{LIST}?privacy_mode=__unset__&page_size=1&page=2"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["data"]["total"], 2);
    assert_eq!(page["data"]["items"][0]["id"], ids[0]);
    let (status, page) = api(
        &app,
        "GET",
        &format!("{LIST}?privacy_mode=%20training_off%20&sort_by=upstream_billing_rate"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["data"]["total"], 1);
    assert_eq!(page["data"]["items"][0]["id"], ids[3]);
    let (status, export) = api(
        &app,
        "GET",
        &format!("{LIST}/data?privacy_mode=%20training_off%20"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let accounts = export["data"]["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0]["name"], "off");
    let (status, result) = api(
        &app,
        "POST",
        &format!("{LIST}/bulk-update"),
        Some(json!({"filters":{"privacy_mode":"training_off"},"schedulable":false})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["success_ids"], json!([ids[3]]));
}

#[tokio::test]
async fn billing_rate_sort_pages_unknown_accounts_by_id() {
    let (_dir, app, _db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let mut ids = Vec::new();
    for name in ["zulu", "alpha"] {
        let (status,row)=api(&app,"POST",LIST,Some(json!({"name":name,"type":"apikey","platform":"openai","credentials":{"api_key":uuid::Uuid::now_v7()}})),jwt).await;
        assert_eq!(status, 200);
        ids.push(row["data"]["id"].as_str().unwrap().to_owned());
    }
    ids.sort();
    for (order, expected) in [("asc", &ids[0]), ("desc", &ids[1])] {
        let (status,page)=api(&app,"GET",&format!("{LIST}?platform=openai&sort_by=upstream_billing_rate&sort_order={order}&page_size=1"),None,jwt).await;
        assert_eq!(status, 200);
        assert_eq!(page["data"]["total"], 2);
        assert_eq!(
            page["data"]["items"][0]["id"].as_str(),
            Some(expected.as_str())
        );
    }
}

#[tokio::test]
async fn account_dates_sort_before_pagination_with_postgres_precision_and_null_order() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let mut ids = Vec::new();
    for (name, time, created) in [
        (
            "late",
            Some(1700000000123457_i64),
            "2023-11-14T22:13:20.123457Z",
        ),
        ("unused", None, "2023-11-14T22:13:20.123Z"),
        (
            "early",
            Some(1700000000123456),
            "2023-11-14T22:13:20.123456Z",
        ),
    ] {
        let (status, row) = api(&app,"POST",LIST,Some(json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}})),jwt).await;
        assert_eq!(status, 200);
        let id = row["data"]["id"].as_str().unwrap().to_owned();
        sqlx::query(
            "UPDATE upstream_account_data SET last_used_us=?,created_at=? WHERE account_id=?",
        )
        .bind(time)
        .bind(created)
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
        ids.push(id);
    }
    for (order, page, index) in [("asc", 1, 2), ("asc", 3, 1), ("desc", 1, 1), ("desc", 2, 0)] {
        let (status, rows) = api(
            &app,
            "GET",
            &format!("{LIST}?sort_by=last_used_at&sort_order={order}&page={page}&page_size=1"),
            None,
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(rows["data"]["items"][0]["id"], ids[index]);
    }
    for (page, index) in [(1, 1), (2, 2), (3, 0)] {
        let (status, rows) = api(
            &app,
            "GET",
            &format!("{LIST}?sort_by=created_at&sort_order=asc&page={page}&page_size=1"),
            None,
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(rows["data"]["items"][0]["id"], ids[index]);
    }
    let detail = api(&app, "GET", &format!("{LIST}/{}", ids[2]), None, jwt)
        .await
        .1;
    assert_eq!(
        detail["data"]["last_used_at"],
        "2023-11-14T22:13:20.123456Z"
    );
}

#[tokio::test]
async fn bound_account_tiers_restore_source_values_once() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let source = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,2)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    for tier in [Some("historical"), None] {
        let old = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
            .bind(&old)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO legacy_account_tiers(account_id,subscription_tier) VALUES(?,?)")
            .bind(&old)
            .bind(tier)
            .execute(&db)
            .await
            .unwrap();
        let data = json!({"accounts":[{"name":old,"platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7(),"tier_id":"derived"}}],"proxies":[]});
        let request = json!({"data":data,"migration_origin":{"source_id":source,"source_account_id":old,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))}});
        let (status, result) = api(&app, "POST", DATA, Some(request.clone()), jwt).await;
        assert_eq!(status, 200);
        let id = result["data"]["migration_binding"]["account_id"]
            .as_str()
            .unwrap();
        let filter = tier.unwrap_or("__unrecognized__");
        let (status, page) = api(
            &app,
            "GET",
            &format!("{LIST}?subscription_tier={filter}"),
            None,
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(page["data"]["total"], 1);
        assert_eq!(page["data"]["items"][0]["id"], id);
        sqlx::query(
            "UPDATE upstream_account_data SET subscription_tier='changed' WHERE account_id=?",
        )
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("DELETE FROM account_import_receipts")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(api(&app, "POST", DATA, Some(request), jwt).await.1, result);
        let detail = api(&app, "GET", &format!("{LIST}/{id}"), None, jwt).await.1;
        assert_eq!(detail["data"]["subscription_tier"], "changed");
    }
}

#[tokio::test]
async fn bound_account_groups_use_source_ids_and_preserve_later_edits() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let source = uuid::Uuid::now_v7().to_string();
    let old = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(&old)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO groups(id,name,platform) VALUES('grp-a','A','openai'),('grp-b','B','openai'),('grp-d','openai-default','openai');
                   UPDATE groups SET deleted_at=1 WHERE id='grp-b'").execute(&db).await.unwrap();
    for (group, prio) in [("grp-a", 7), ("grp-b", 77)] {
        sqlx::query("INSERT INTO legacy_account_group_memberships(account_id,group_id,priority,created_us) VALUES(?,?,?,1234567)").bind(&old).bind(group).bind(prio).execute(&db).await.unwrap();
    }
    sqlx::query("INSERT INTO legacy_account_group_manifest VALUES(1,?,2)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    let data = json!({"accounts":[{"NaMe":"migrate grouped","PLATFORM":"openai","TYPE":"apikey","Credentials":{"api_key":uuid::Uuid::now_v7()}}],"proxies":[]});
    let input = json!({"data":data,"skip_default_group_bind":false,"migration_origin":{"source_id":source,"source_account_id":old,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))}});
    let notices = || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT event_type,payload FROM account_scheduler_events ORDER BY id",
        )
        .fetch_all(&db)
    };
    let (status, failed) = api(&app, "POST", DATA, Some(input.clone()), jwt).await;
    assert_eq!(status, 409);
    assert_eq!(failed["reason"], "MIGRATION_GROUP_MISMATCH");
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM upstream_accounts WHERE name='migrate grouped'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(n, 0);
    sqlx::query("UPDATE groups SET deleted_at=NULL WHERE id='grp-b'")
        .execute(&db)
        .await
        .unwrap();
    assert!(notices().await.unwrap().is_empty());
    let preview = api(
        &app,
        "POST",
        "admin/accounts/data/preflight",
        Some(input.clone()),
        jwt,
    )
    .await;
    assert_eq!(preview.0, 200);
    assert_eq!(
        preview.1["data"]["group_memberships"],
        json!({
            "source":2,"destination":2,"missing":0,"additional":0,"priority_changed":0,"created_at_changed":0,"group_state_changed":0
        })
    );
    assert!(notices().await.unwrap().is_empty());
    sqlx::query("CREATE TRIGGER reject_bound_groups BEFORE INSERT ON account_scheduler_events WHEN NEW.event_type='account_groups_changed' BEGIN SELECT RAISE(ABORT,'synthetic'); END").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", DATA, Some(input.clone()), jwt).await.0,
        503
    );
    assert!(notices().await.unwrap().is_empty());
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM account_import_origins),(SELECT count(*) FROM account_import_receipts)").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (0, 0, 0));
    sqlx::query("DROP TRIGGER reject_bound_groups")
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER alter_import_group AFTER INSERT ON upstream_account_groups
        BEGIN UPDATE upstream_account_groups SET priority=NEW.priority+1
        WHERE account_id=NEW.account_id AND group_id=NEW.group_id; END",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, mismatch) = api(&app, "POST", DATA, Some(input.clone()), jwt).await;
    assert_eq!(status, 409);
    assert_eq!(mismatch["reason"], "MIGRATION_GROUP_MISMATCH");
    assert!(notices().await.unwrap().is_empty());
    sqlx::query("DROP TRIGGER alter_import_group")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER alter_import_stamp AFTER INSERT ON upstream_account_groups
        BEGIN UPDATE upstream_account_groups SET created_us=NEW.created_us+1
        WHERE account_id=NEW.account_id AND group_id=NEW.group_id; END",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, mismatch) = api(&app, "POST", DATA, Some(input.clone()), jwt).await;
    assert_eq!(status, 409);
    assert_eq!(mismatch["reason"], "MIGRATION_GROUP_MISMATCH");
    assert!(notices().await.unwrap().is_empty());
    sqlx::query("DROP TRIGGER alter_import_stamp")
        .execute(&db)
        .await
        .unwrap();
    let (status, reply) = api(&app, "POST", DATA, Some(input.clone()), jwt).await;
    assert_eq!(status, 200);
    let target = reply["data"]["migration_binding"]["account_id"]
        .as_str()
        .unwrap();
    let read = || {
        sqlx::query_as::<_,(String,i64)>("SELECT group_id,priority FROM upstream_account_groups WHERE account_id=? ORDER BY group_id").bind(target).fetch_all(&db)
    };
    assert_eq!(
        read().await.unwrap(),
        vec![("grp-a".into(), 7), ("grp-b".into(), 77)]
    );
    let detail_path = format!("{LIST}/{target}");
    let detail = api(&app, "GET", &detail_path, None, jwt).await.1;
    let memberships = &detail["data"]["account_groups"];
    assert_eq!(memberships[0]["account_id"], target);
    assert_eq!(memberships[0]["group_id"], "grp-a");
    assert_eq!(memberships[0]["priority"], 7);
    assert_eq!(memberships[0]["created_at"], "1970-01-01T00:00:01.234567Z");
    assert_eq!(memberships[0]["group"], detail["data"]["groups"][0]);
    assert_eq!(memberships[0]["group"]["rate_multiplier"], 1);
    assert_eq!(memberships[1]["priority"], 77);
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id='grp-b'")
        .execute(&db)
        .await
        .unwrap();
    let listed = api(&app, "GET", LIST, None, jwt).await.1;
    let listed = &listed["data"]["items"][0];
    assert_eq!(listed["group_ids"], json!(["grp-a", "grp-b"]));
    assert_eq!(listed["groups"].as_array().unwrap().len(), 1);
    assert_eq!(listed["account_groups"][1]["group_id"], "grp-b");
    assert!(listed["account_groups"][1].get("group").is_none());
    sqlx::query("DELETE FROM upstream_account_groups WHERE account_id=? AND group_id='grp-b'")
        .bind(target)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE upstream_account_groups SET priority=8,created_us=1234568 WHERE account_id=? AND group_id='grp-a'",
    )
    .bind(target)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO upstream_account_groups(account_id,group_id,priority) VALUES(?,'grp-d',33)",
    )
    .bind(target)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE groups SET deleted_at=1 WHERE id='grp-b'")
        .execute(&db)
        .await
        .unwrap();
    let (status, after_edit) = api(
        &app,
        "POST",
        "admin/accounts/data/preflight",
        Some(input.clone()),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(after_edit["data"]["already_bound"], true);
    assert_eq!(
        after_edit["data"]["group_memberships"],
        json!({
            "source":2,"destination":2,"missing":1,"additional":1,"priority_changed":1,"created_at_changed":1,"group_state_changed":1
        })
    );
    sqlx::query("DELETE FROM account_import_receipts")
        .execute(&db)
        .await
        .unwrap();
    let expected: Vec<(String, String)> = vec![
        ("account_changed".into(), "null".into()),
        (
            "account_groups_changed".into(),
            json!({"group_ids":["grp-a","grp-b"]}).to_string(),
        ),
    ];
    assert_eq!(notices().await.unwrap(), expected);
    assert_eq!(api(&app, "POST", DATA, Some(input), jwt).await.1, reply);
    assert_eq!(notices().await.unwrap(), expected);
    assert_eq!(
        read().await.unwrap(),
        vec![("grp-a".into(), 8), ("grp-d".into(), 33)]
    );
}

#[tokio::test]
async fn bound_import_keeps_the_source_account_disabled_until_an_admin_changes_it() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let source = uuid::Uuid::now_v7().to_string();
    let old_id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(&old_id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_scheduling VALUES(?,'disabled',0,2000000000000001)")
        .bind(&old_id)
        .execute(&db)
        .await
        .unwrap();
    #[cfg(feature = "legacy-postgres")]
    {
        let store = easyapi::Store::open(&_dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let mut tx = db.begin().await.unwrap();
        store
            .archive_account_reasons(
                &mut tx,
                source.parse().unwrap(),
                old_id.parse().unwrap(),
                "synthetic source error",
                r#"{"error_message":"synthetic source delay","until_unix":2000000001}"#,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let historical_name = "旧".repeat(100);
    let data = json!({"accounts":[{"name":historical_name,"type":"apikey","platform":"openai","credentials":{"api_key":uuid::Uuid::now_v7()}}],"proxies":[]});
    let input = json!({"data":data,"migration_origin":{"source_id":source,"source_account_id":old_id,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))}});
    let (code, reply) = api(&app, "POST", DATA, Some(input.clone()), jwt).await;
    assert_eq!(code, 200);
    let id = reply["data"]["migration_binding"]["account_id"]
        .as_str()
        .unwrap();
    let path = format!("{LIST}/{id}");
    let (code, detail) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(detail["data"]["name"], historical_name);
    assert_eq!(detail["data"]["status"], "disabled");
    assert_eq!(detail["data"]["schedulable"], false);
    assert_eq!(
        detail["data"]["temp_unschedulable_until"],
        "2033-05-18T03:33:21Z"
    );
    #[cfg(feature = "legacy-postgres")]
    {
        assert_eq!(detail["data"]["error_message"], "synthetic source error");
        let (status, state) = api(
            &app,
            "GET",
            &format!("{path}/temp-unschedulable"),
            None,
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            state["data"]["state"]["error_message"],
            "synthetic source delay"
        );
        assert_eq!(
            api(&app, "POST", &format!("{path}/clear-error"), None, jwt)
                .await
                .0,
            200
        );
    }
    sqlx::query("UPDATE upstream_account_data SET status='active',schedulable=1,temp_unschedulable_until=NULL WHERE account_id=?").bind(id).execute(&db).await.unwrap();
    sqlx::query("DELETE FROM account_import_receipts")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", DATA, Some(input), jwt).await.1, reply);
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(detail["data"]["status"], "active");
    assert_eq!(detail["data"]["schedulable"], true);
    assert!(detail["data"]["temp_unschedulable_until"].is_null());
    assert_eq!(detail["data"]["error_message"], "");
}

#[tokio::test]
async fn bound_import_restores_scheduler_deadlines_once() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let source = uuid::Uuid::now_v7().to_string();
    let origin = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(&origin)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO legacy_account_deadlines VALUES(?,1900000000123456,2000000000123456,NULL)",
    )
    .bind(&origin)
    .execute(&db)
    .await
    .unwrap();
    let data = json!({"accounts":[{"name":"quota","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}}],"proxies":[]});
    let input = json!({"data":data,"migration_origin":{"source_id":source,"source_account_id":origin,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))}});
    let (status, reply) = api(&app, "POST", DATA, Some(input.clone()), token).await;
    assert_eq!(status, 200);
    let id = reply["data"]["migration_binding"]["account_id"]
        .as_str()
        .unwrap();
    let read = || {
        sqlx::query_as::<_,(Option<i64>,Option<i64>,Option<i64>)>("SELECT rate_limited_at,rate_limit_reset_at,overload_until FROM upstream_account_data WHERE account_id=?").bind(id).fetch_one(&db)
    };
    assert_eq!(
        read().await.unwrap(),
        (Some(1900000000), Some(2000000001), None)
    );
    let (status, _) = api(
        &app,
        "POST",
        &format!("{LIST}/{id}/clear-rate-limit"),
        None,
        token,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(api(&app, "POST", DATA, Some(input), token).await.1, reply);
    assert_eq!(read().await.unwrap(), (None, None, None));
}

#[tokio::test]
async fn migrated_gemini_policy_can_share_only_the_daily_window() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let jwt = login(&app, "a").await;
    let token = jwt["access_token"].as_str();
    let id = archive_row(&app,&db,token,json!({"name":"gemini","platform":"gemini","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}})).await;
    for (policy, daily, minute_limit) in [
        (
            json!({"tiers":{"AISTUDIO_FREE":{"pro_rpd":17}}}),
            "gemini_pro_daily",
            2,
        ),
        (
            json!({"quota_rules":{"AISTUDIO_FREE":{"shared_rpd":17,"gemini_pro":{"rpm":3}}}}),
            "gemini_shared_daily",
            3,
        ),
    ] {
        sqlx::query("INSERT OR REPLACE INTO gemini_quota_settings VALUES('gemini_quota_policy',?)")
            .bind(policy.to_string())
            .execute(&db)
            .await
            .unwrap();
        let (status, response) = api(&app, "GET", &format!("{LIST}/{id}/usage"), None, token).await;
        assert_eq!(status, 200);
        let data = &response["data"];
        assert_eq!(data[daily]["limit_requests"], 17);
        assert_eq!(data["gemini_pro_minute"]["limit_requests"], minute_limit);
        assert!(data.get("gemini_shared_minute").is_none());
        assert_eq!(
            data.get("gemini_flash_daily").is_none(),
            daily == "gemini_shared_daily"
        );
    }
}

#[tokio::test]
async fn gemini_usage_refresh_and_batch_select_the_account_quota_pool() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    for (kind, creds, daily, minute, daily_limit, minute_limit) in [
        (
            "apikey",
            json!({}),
            "gemini_flash_daily",
            "gemini_flash_minute",
            1500,
            15,
        ),
        (
            "oauth",
            json!({"oauth_type":"google_one","tier_id":"ai_premium"}),
            "gemini_shared_daily",
            "gemini_shared_minute",
            1500,
            120,
        ),
        (
            "oauth",
            json!({"project_id":"example","tier_id":"ultra-tier"}),
            "gemini_shared_daily",
            "gemini_shared_minute",
            2000,
            120,
        ),
        (
            "apikey",
            json!({"tier_id":"aistudio_paid"}),
            "gemini_pro_daily",
            "gemini_pro_minute",
            -1,
            1000,
        ),
    ] {
        let mut creds = creds;
        creds[if kind == "apikey" {
            "api_key"
        } else {
            "access_token"
        }] = json!(uuid::Uuid::now_v7());
        let target = archive_row(
            &app,
            &db,
            jwt,
            json!({"name":"quota","type":kind,"platform":"gemini","credentials":creds}),
        )
        .await;
        let id = target.as_str();
        sqlx::query("UPDATE upstream_account_data SET status='error',rate_limit_reset_at=unixepoch()+3600 WHERE account_id=?").bind(id).execute(&db).await.unwrap();
        let (single_status, single) = api(
            &app,
            "GET",
            &format!("{LIST}/{id}/usage?source=active&force=true"),
            None,
            jwt,
        )
        .await;
        let (batch_status, batch) = api(
            &app,
            "POST",
            "admin/accounts/usage/batch",
            Some(json!({"account_ids":[id]})),
            jwt,
        )
        .await;
        assert_eq!((single_status, batch_status), (200, 200));
        assert!(sqlx::query_scalar::<_,bool>("SELECT status='error' AND rate_limit_reset_at>unixepoch() FROM upstream_account_data WHERE account_id=?").bind(id).fetch_one(&db).await.unwrap());
        for info in [&single["data"], &batch["data"]["usage"][id]] {
            assert_eq!(info.get("five_hour"), Some(&Value::Null));
            assert!(info["updated_at"].is_string());
            if daily_limit < 0 {
                assert!(info.get(daily).is_none());
            } else {
                assert_eq!(info[daily]["limit_requests"], daily_limit);
            }
            assert_eq!(info[minute]["limit_requests"], minute_limit);
            assert!(info[minute].get("used_requests").is_none());
            assert_eq!(info[minute]["window_stats"]["requests"], 0);
        }
    }
}

#[tokio::test]
async fn local_usage_refresh_obeys_test_marker_and_provider_precedence() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    for (platform, kind, marker, source) in [
        ("anthropic", "oauth", json!(true), "active"),
        ("anthropic", "oauth", json!("true"), "passive"),
        ("anthropic", "oauth", json!(false), "active"),
        ("openai", "setup-token", json!(true), "active"),
        ("gemini", "setup-token", json!(true), "passive"),
    ] {
        let row = json!({"name":"refresh","platform":platform,"type":kind,
            "credentials":{"access_token":uuid::Uuid::now_v7()},"extra":{"synthetic_ui_test":marker,"enable_tls_fingerprint":marker==false,
            "synthetic_window_stats":{"requests":"7","tokens":17,"cost":"0.125"},"passive_usage_7d_utilization":0.2}});
        let target = if platform == "openai" {
            let (code, created) = api(&app, "POST", LIST, Some(row), jwt).await;
            assert_eq!(code, 200);
            created["data"]["id"].as_str().unwrap().to_owned()
        } else {
            archive_row(&app, &db, jwt, row).await
        };
        let id = target.as_str();
        let (status, result) = api(
            &app,
            "GET",
            &format!("{LIST}/{id}/usage?source={source}&force=true"),
            None,
            jwt,
        )
        .await;
        if platform == "gemini" {
            assert_eq!(status, 500);
            continue;
        }
        assert_eq!(status, 200);
        let (batch_status, batch) = api(
            &app,
            "POST",
            "admin/accounts/usage/batch",
            Some(json!({"account_ids":[id],"force":true})),
            jwt,
        )
        .await;
        assert_eq!(batch_status, 200);
        let batch_view = &batch["data"]["usage"][id];
        for view in [&result["data"], batch_view] {
            if platform == "anthropic" {
                assert_eq!(view["source"], "passive");
                assert_eq!(view["seven_day"]["utilization"], 20.0);
                if marker != true {
                    assert_ne!(view["five_hour"]["window_stats"]["requests"], 7);
                    continue;
                }
                assert_eq!(
                    view["five_hour"]["window_stats"],
                    json!({"requests":7,"tokens":17,"cost":0.125,"standard_cost":0.0,"user_cost":0.0})
                );
            } else {
                assert!(view.get("source").is_none());
                assert!(view.get("seven_day").is_none());
                assert_eq!(view["five_hour"]["utilization"], 0);
            }
        }
    }
}

#[tokio::test]
async fn bound_migration_accepts_backup_only_account_types_without_exposing_secrets() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let source = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    for (kind, platform, key) in [
        ("bedrock", "anthropic", "aws_secret_access_key"),
        ("service_account", "gemini", "service_account_json"),
    ] {
        let origin = uuid::Uuid::now_v7().to_string();
        let secret = uuid::Uuid::now_v7().to_string();
        let mut credentials = json!({});
        credentials[key] = json!(secret);
        let data = json!({"proxies":[],"accounts":[{"name":kind,"type":kind,"platform":platform,"credentials":credentials}]});
        let (code, ordinary) = api(&app, "POST", DATA, Some(json!({"data":data})), jwt).await;
        assert_eq!(code, 200);
        assert_eq!(ordinary["data"]["account_failed"], 1);
        let bound = json!({"data":data,"migration_origin":{"source_id":source,"source_account_id":origin,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))}});
        let (code, created) = api(&app, "POST", DATA, Some(bound.clone()), jwt).await;
        assert_eq!(code, 200);
        assert_eq!(created["data"]["account_created"], 1);
        let target = created["data"]["migration_binding"]["account_id"]
            .as_str()
            .unwrap();
        let (code, detail) = api(&app, "GET", &format!("{LIST}/{target}"), None, jwt).await;
        assert_eq!(code, 404);
        for response in [&ordinary, &created, &detail] {
            assert!(!response.to_string().contains(&secret));
        }
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.platform=? AND a.account_type=? AND length(d.envelope)>0 AND instr(d.envelope,cast(? as blob))=0").bind(target).bind(platform).bind(kind).bind(&secret).fetch_one(&db).await.unwrap(),1);
        assert_eq!(api(&app, "POST", DATA, Some(bound), jwt).await.1, created);
    }
}

#[tokio::test]
async fn scoped_usage_rejects_a_mixed_batch_before_returning_any_accounts() {
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let mut ids = Vec::new();
    for kind in ["oauth", "setup-token"] {
        let (status,data)=api(&app,"POST",LIST,Some(json!({"name":kind,"platform":"openai","type":kind,"credentials":{"access_token":uuid::Uuid::now_v7()}})),jwt).await;
        assert_eq!(status, 200);
        ids.push(data["data"]["id"].as_str().unwrap().to_owned());
    }
    let (status,key)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"usage reader","enabled":true,"policy":{"rules":[{"permissions":["accounts.usage.read"],"include_ungrouped":true,"all_groups":true,"account_types":["oauth"],"platforms":["openai"]}]}})),jwt).await;
    assert_eq!(status, 200);
    for (selected, expected) in [
        (json!([ids[0]]), 200),
        (json!(ids), 404),
        (json!([uuid::Uuid::now_v7()]), 404),
    ] {
        let req = Request::post("/api/v1/admin/accounts/usage/batch")
            .header("content-type", "application/json")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::from(json!({"account_ids":selected}).to_string()))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status().as_u16(), expected);
        if expected == 404 {
            let reply: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap())
                    .unwrap();
            assert_eq!(reply["reason"], "SCOPED_ACCOUNT_NOT_FOUND");
            assert!(reply.get("data").is_none());
        }
    }
}

#[tokio::test]
async fn batch_usage_reads_passive_windows_even_when_forced() {
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (status,row)=api(&app,"POST",LIST,Some(json!({"name":"usage","platform":"openai","type":"oauth","credentials":{},"extra":{"codex_7d_used_percent":"37.5","codex_5h_used_percent":92,"codex_5h_reset_at":"2025-01-01T10:00:00Z","codex_usage_updated_at":"2025-01-01T10:00:00Z"}})),jwt).await;
    assert_eq!(status, 200);
    let id = row["data"]["id"].as_str().unwrap();
    let missing = uuid::Uuid::now_v7().to_string();
    let path = "admin/accounts/usage/batch";
    let input = json!({"account_ids":[id,id,missing],"force":true});
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(input.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, out) = api(&app, "POST", path, Some(input), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(out["data"]["usage"][id]["source"], "passive");
    assert_eq!(out["data"]["usage"][id]["seven_day"]["utilization"], 37.5);
    assert_eq!(
        out["data"]["usage"][id]["seven_day"]["remaining_seconds"],
        0
    );
    assert_eq!(out["data"]["usage"][id]["five_hour"]["utilization"], 0.0);
    assert!(out["data"]["errors"][&missing].is_string());
    assert!(out["data"]["usage"][id].get("seven_day_fable").is_none());
}

#[tokio::test]
async fn compact_editor_saves_mode_and_keeps_probe_observations() {
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    for kind in ["apikey", "oauth", "setup-token"] {
        let row = json!({"name":format!("compact-{kind}"),"platform":"openai","type":kind,"credentials":{"fixture":true},
            "extra":{"openai_compact_mode":"force_on","openai_compact_supported":false}});
        let (code, created) = api(&app, "POST", LIST, Some(row), jwt).await;
        assert_eq!(code, 200);
        assert_eq!(created["data"]["extra"]["openai_compact_mode"], "force_on");
        let path = format!("{LIST}/{}", created["data"]["id"].as_str().unwrap());
        let prefix = if kind == "apikey" {
            "openai_apikey"
        } else {
            "openai_oauth"
        };
        let ws_mode = format!("{prefix}_responses_websockets_v2_mode");
        let ws_enabled = format!("{prefix}_responses_websockets_v2_enabled");
        let mut extra = json!({"openai_compact_mode":"force_off","openai_compact_supported":true});
        extra[&ws_mode] = "off".into();
        extra[&ws_enabled] = false.into();
        let (code, reply) = api(&app, "PUT", &path, Some(json!({"extra":extra})), jwt).await;
        assert_eq!(code, 200);
        assert_eq!(reply["data"]["extra"]["openai_compact_mode"], "force_off");
        assert_eq!(reply["data"]["extra"]["openai_compact_supported"], false);
        extra.as_object_mut().unwrap().remove("openai_compact_mode");
        assert_eq!(
            api(&app, "PUT", &path, Some(json!({"extra":extra})), jwt)
                .await
                .0,
            200
        );
        let detail = api(&app, "GET", &path, None, jwt).await.1;
        assert!(detail["data"]["extra"].get("openai_compact_mode").is_none());
        assert_eq!(detail["data"]["extra"][&ws_mode], "off");
    }
}

#[tokio::test]
async fn openai_key_editor_can_clear_forced_route_without_overwriting_probe() {
    let (_dir, app, _) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let row = json!({"name":"editable route","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()},
        "extra":{"openai_responses_mode":"force_responses","openai_responses_supported":true,"openai_ws_enabled":true}});
    let (code, created) = api(&app, "POST", LIST, Some(row), jwt).await;
    assert_eq!(code, 200);
    assert_eq!(created["data"]["extra"]["openai_ws_enabled"], true);
    let path = format!("{LIST}/{}", created["data"]["id"].as_str().unwrap());
    let mut extra = json!({"openai_responses_mode":"force_chat_completions","openai_responses_supported":false,
        "openai_apikey_responses_websockets_v2_mode":"off","openai_apikey_responses_websockets_v2_enabled":false});
    let (code, out) = api(&app, "PUT", &path, Some(json!({"extra":extra})), jwt).await;
    assert_eq!(code, 200);
    assert_eq!(
        out["data"]["extra"]["openai_responses_mode"],
        "force_chat_completions"
    );
    assert_eq!(out["data"]["extra"]["openai_responses_supported"], true);
    assert!(out["data"]["extra"].get("openai_ws_enabled").is_none());
    extra
        .as_object_mut()
        .unwrap()
        .remove("openai_responses_mode");
    extra["openai_apikey_responses_websockets_v2_mode"] = "ctx_pool".into();
    extra["openai_apikey_responses_websockets_v2_enabled"] = true.into();
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"extra":extra})), jwt)
            .await
            .0,
        200
    );
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert!(
        detail["data"]["extra"]
            .get("openai_responses_mode")
            .is_none()
    );
    assert_eq!(
        detail["data"]["extra"]["openai_apikey_responses_websockets_v2_mode"],
        "ctx_pool"
    );
}

#[tokio::test]
async fn archived_protocol_edits_preserve_the_key() {
    for platform in ["kimi", "deepseek", "minimax", "zhipu"] {
        check_archive_edit(
            platform,
            "apikey",
            json!({"openai_responses_supported":true}),
            json!({"credentials":{"api_protocol":"chat_completions"}}),
        )
        .await;
    }
}

#[tokio::test]
async fn batch_create_preflights_billing_and_preserves_mixed_results() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let path = "admin/accounts/batch";
    let account = json!({"name":"batch-first","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}});
    let mut invalid = account.clone();
    invalid["extra"] = json!({"openai_long_context_billing_enabled":"yes"});
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(json!({"accounts":[account]})),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(json!({"accounts":[account,invalid]})),
            jwt
        )
        .await
        .0,
        400
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_accounts WHERE name='batch-first'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
    invalid = account.clone();
    invalid["name"] = "negative".into();
    invalid["rate_multiplier"] = (-1).into();
    let (code, reply) = api(
        &app,
        "POST",
        path,
        Some(json!({"accounts":[account,invalid]})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(reply["data"]["success"], 1);
    assert_eq!(reply["data"]["failed"], 1);
    assert!(reply["data"]["results"][0]["id"].is_string());
    assert_eq!(
        reply["data"]["results"][1],
        json!({"name":"negative","success":false,"error":"rate_multiplier must be >= 0"})
    );
}

#[tokio::test]
async fn batch_credential_fields_preflight_all_ids_and_preserve_duplicates() {
    let (_dir, app, db) = fixture().await;
    let jwt = login(&app, "a").await;
    let jwt = jwt["access_token"].as_str();
    let path = "admin/accounts/batch-update-credentials";
    let (code,row)=api(&app,"POST",LIST,Some(json!({"name":"batch-field","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()}})),jwt).await;
    assert_eq!(code, 200);
    let id = row["data"]["id"].as_str().unwrap();
    let envelope = || {
        sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT envelope FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
    };
    let before = envelope().await.unwrap();
    let input = |ids: Value, v: Value| json!({"account_ids":ids,"field":"intercept_warmup_requests","value":v});
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(input(json!([id]), true.into())),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(input(json!([id]), "true".into())),
            jwt
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(input(json!([id, uuid::Uuid::now_v7()]), true.into())),
            jwt
        )
        .await
        .0,
        404
    );
    assert_eq!(before, envelope().await.unwrap());
    let (code, out) = api(
        &app,
        "POST",
        path,
        Some(input(json!([id, id]), true.into())),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(out["data"]["success_ids"], json!([id, id]));
    assert_eq!(out["data"]["failed_ids"], json!([]));
    assert_ne!(before, envelope().await.unwrap());
}

#[tokio::test]
async fn quota_notification_settings_round_trip_globally_and_per_dimension() {
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let recipients = json!([{"email":"ops@example.test","disabled":false,"verified":true}]);
    let settings = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"account_quota_notify_enabled":true,"account_quota_notify_emails":recipients})),
        jwt,
    )
    .await;
    assert_eq!(settings.0, 200);
    assert_eq!(
        settings.1["data"]["account_quota_notify_emails"],
        recipients
    );
    let public = api(&app, "GET", "settings/public", None, None).await.1;
    assert_eq!(public["data"]["account_quota_notify_enabled"], true);
    assert!(public["data"].get("account_quota_notify_emails").is_none());
    let row = json!({"name":"notify","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()},
        "extra":{"quota_daily_limit":10,"quota_notify_daily_enabled":true,"quota_notify_daily_threshold":1.25,"quota_notify_daily_threshold_type":"fixed",
        "quota_notify_weekly_enabled":false,"quota_notify_weekly_threshold":0,"quota_notify_total_enabled":true,"quota_notify_total_threshold":15,"quota_notify_total_threshold_type":"percentage"}});
    let (code, created) = api(&app, "POST", LIST, Some(row), jwt).await;
    assert_eq!(code, 200);
    let account = &created["data"];
    assert_eq!(account["quota_notify_daily_enabled"], true);
    assert_eq!(account["quota_notify_daily_threshold"], 1.25);
    assert!(account.get("quota_notify_weekly_enabled").is_none());
    assert!(account.get("quota_notify_weekly_threshold").is_none());
    assert_eq!(
        account["extra"]["quota_notify_total_threshold_type"],
        "percentage"
    );
    let path = format!("{LIST}/{}", account["id"].as_str().unwrap());
    let (code,edited)=api(&app,"PUT",&path,Some(json!({"extra":{"quota_daily_limit":10,"quota_notify_total_enabled":true,"quota_notify_total_threshold":8,"quota_notify_total_threshold_type":"fixed"}})),jwt).await;
    assert_eq!(code, 200);
    assert!(
        edited["data"]["extra"]
            .get("quota_notify_daily_enabled")
            .is_none()
    );
    assert_eq!(edited["data"]["quota_notify_total_threshold"], 8);
    let (_, disabled) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({"account_quota_notify_enabled":false})),
        jwt,
    )
    .await;
    assert_eq!(disabled["data"]["account_quota_notify_emails"], recipients);
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["quota_notify_total_enabled"],
        true
    );
}

#[tokio::test]
async fn reset_quota_clears_all_usage_but_keeps_window_policy() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let row = json!({"name":"metered","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7()},
        "extra":{"quota_limit":30,"quota_used":30,"quota_daily_limit":10,"quota_daily_used":8,"quota_weekly_limit":20,"quota_weekly_used":15,
        "quota_daily_start":"2099-01-01T00:00:00Z","quota_weekly_start":"2099-01-01T00:00:00Z",
        "quota_daily_reset_mode":"fixed","quota_weekly_reset_mode":"fixed","quota_reset_timezone":"Asia/Shanghai"}});
    let (code, created) = api(&app, "POST", LIST, Some(row), jwt).await;
    assert_eq!(code, 200);
    let id = created["data"]["id"].as_str().unwrap();
    let path = format!("{LIST}/{id}");
    let reset = format!("{path}/reset-quota");
    assert_eq!(
        api(&app, "POST", &reset, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    sqlx::query("CREATE TRIGGER refuse_quota_event BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert!(api(&app, "POST", &reset, None, jwt).await.0 >= 500);
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["quota_used"],
        30
    );
    sqlx::query("DROP TRIGGER refuse_quota_event")
        .execute(&db)
        .await
        .unwrap();
    let (code, after) = api(&app, "POST", &reset, None, jwt).await;
    assert_eq!(code, 200);
    let result = &after["data"];
    for key in ["quota_used", "quota_daily_used", "quota_weekly_used"] {
        assert_eq!(result[key], 0);
    }
    for key in [
        "quota_daily_start",
        "quota_weekly_start",
        "quota_daily_reset_at",
        "quota_weekly_reset_at",
    ] {
        assert!(result["extra"].get(key).is_none());
    }
    for key in [
        "quota_limit",
        "quota_daily_limit",
        "quota_weekly_limit",
        "quota_weekly_reset_mode",
        "quota_daily_reset_mode",
        "quota_reset_timezone",
    ] {
        assert_eq!(result[key], created["data"][key]);
    }
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["quota_used"],
        0
    );
    let parent = json!({"name":"parent","platform":"openai","type":"oauth","credentials":{"access_token":uuid::Uuid::now_v7()}});
    let created = api(&app, "POST", LIST, Some(parent), jwt).await.1;
    let parent = created["data"]["id"].as_str().unwrap();
    let shadow = api(
        &app,
        "POST",
        &format!("{LIST}/{parent}/shadow"),
        Some(json!({})),
        jwt,
    )
    .await
    .1;
    let child = shadow["data"]["id"].as_str().unwrap();
    let (code, error) = api(
        &app,
        "POST",
        &format!("{LIST}/{child}/reset-quota"),
        None,
        jwt,
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(error["reason"], "SPARK_SHADOW_NO_QUOTA_RESET");
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{LIST}/{}/reset-quota", uuid::Uuid::now_v7()),
            None,
            jwt
        )
        .await
        .0,
        404
    );
}

#[tokio::test]
async fn account_quota_windows_round_trip_and_preserve_current_usage() {
    let (_dir, app, _db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let row = json!({"platform":"openai","type":"apikey","name":"quota","credentials":{"api_key":uuid::Uuid::now_v7()},
        "extra":{"quota_daily_limit":12.75,"quota_daily_used":8,"quota_daily_start":"2001-01-01T00:00:00Z","quota_daily_reset_mode":"fixed","quota_daily_reset_hour":9,
        "quota_weekly_limit":27,"quota_weekly_reset_mode":"fixed","quota_reset_timezone":"Asia/Shanghai","quota_limit":50,"quota_used":3}});
    let (code, created) = api(&app, "POST", LIST, Some(row), jwt).await;
    assert_eq!(code, 200);
    let data = &created["data"];
    assert_eq!(data["quota_daily_limit"], 12.75);
    assert_eq!(data["quota_daily_used"], 0);
    assert_eq!(data["quota_weekly_reset_day"], 1);
    assert_eq!(data["quota_reset_timezone"], "Asia/Shanghai");
    assert!(
        data["quota_daily_reset_at"]
            .as_str()
            .unwrap()
            .ends_with("T01:00:00Z")
    );
    assert!(
        data["quota_weekly_reset_at"]
            .as_str()
            .unwrap()
            .ends_with("T16:00:00Z")
    );
    let path = format!("{LIST}/{}", data["id"].as_str().unwrap());
    let (code, _) = api(
        &app,
        "PUT",
        &path,
        Some(json!({"name":"discard","extra":{"quota_reset_timezone":"Bad/Zone"}})),
        jwt,
    )
    .await;
    assert!(code >= 400);
    let (_, detail) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(detail["data"]["name"], "quota");
    let (code, saved) = api(
        &app,
        "PUT",
        &path,
        Some(json!({"extra":{"quota_limit":30,"quota_used":29,"quota_daily_limit":11}})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(saved["data"]["quota_used"], 3);
    assert_eq!(saved["data"]["extra"]["quota_daily_limit"], 11);
    assert!(saved["data"].get("quota_daily_reset_at").is_none());
    assert!(saved["data"].get("quota_weekly_limit").is_none());
    let list = api(&app, "GET", LIST, None, jwt).await.1;
    assert_eq!(list["data"]["items"][0]["quota_used"], 3);
}

#[tokio::test]
async fn create_openai_replays_first_response_and_rolls_back_invalid_groups() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let key = uuid::Uuid::now_v7().to_string();
    let row = json!({"name":"gateway","platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7(),"base_url":"https://proxy.example.test/v1"},"load_factor":27,"upstream_billing_probe_enabled":true});
    let keyed = async |v: &Value| {
        let req = Request::post(format!("/api/v1/{LIST}"))
            .header("authorization", format!("Bearer {jwt}"))
            .header("content-type", "application/json")
            .header("idempotency-key", &key)
            .body(Body::from(v.to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let replay = res
            .headers()
            .get("x-idempotency-replayed")
            .is_some_and(|v| v == "true");
        let data: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        (status, replay, data)
    };
    let (code, replay, created) = keyed(&row).await;
    assert_eq!(code, 200);
    assert!(!replay);
    let first = &created["data"];
    assert!(first["credentials"].get("api_key").is_none());
    assert_eq!(
        first["credentials"]["base_url"],
        row["credentials"]["base_url"]
    );
    assert_eq!(first["load_factor"], 27);
    assert_eq!(first["extra"]["upstream_billing_probe_enabled"], true);
    let path = format!("{LIST}/{}", first["id"].as_str().unwrap());
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"name":"changed"})),
            Some(jwt)
        )
        .await
        .0,
        200
    );
    assert_eq!(keyed(&row).await, (200, true, created));
    let mut invalid = row;
    invalid["group_ids"] = json!([uuid::Uuid::now_v7()]);
    assert_eq!(keyed(&invalid).await.0, 409);
    assert_eq!(
        api(&app, "POST", LIST, Some(invalid), Some(jwt)).await.0,
        404
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn archived_protocol_rules_keep_order_and_reject_edits() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let row = |rules: Value| {
        json!({
            "name":"rules","platform":"opencode_go","type":"apikey",
            "credentials":{"api_key":uuid::Uuid::now_v7(),"account_mode":"zen","api_protocol":"adaptive","protocol_rules":rules}
        })
    };
    let valid = row(
        json!([{"pattern":" MODEL-* ","protocol":" responses "},{"pattern":"*","protocol":"chat_completions"}]),
    );
    let bad = row(json!([{"pattern":"a*b","protocol":"responses"}]));
    let pack = json!({"data":{"accounts":[valid,bad],"proxies":[]}});
    let (_, receipt) = api(&app, "POST", DATA, Some(pack), jwt).await;
    assert_eq!(receipt["data"]["account_created"], 1);
    assert_eq!(receipt["data"]["account_failed"], 1);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    let export = format!("{DATA}?ids={id}");
    let (_, doc) = api(&app, "GET", &export, None, jwt).await;
    let creds = &doc["data"]["accounts"][0]["credentials"];
    assert_eq!(creds["account_mode"], "zen");
    assert_eq!(
        creds["protocol_rules"],
        json!([{"pattern":"model-*","protocol":"responses"},{"pattern":"*","protocol":"chat_completions"}])
    );
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"credentials":{"protocol_rules":[]}})),
            jwt
        )
        .await
        .0,
        404
    );
    assert!(
        api(&app, "GET", &export, None, jwt).await.1["data"]["accounts"] == doc["data"]["accounts"]
    );
}

const DATA: &str = "admin/accounts/data";
const LIST: &str = "admin/accounts";

async fn patch_credentials(app: &Router, path: &str, key: &str, fields: Value) -> (u16, Value) {
    let req = Request::put(format!("/api/v1/{path}"))
        .header("x-api-key", key)
        .header("content-type", "application/json")
        .body(Body::from(json!({"credentials":fields}).to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let code = res.status().as_u16();
    let reply: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    (code, reply)
}

#[tokio::test]
async fn file_import_runs_oauth_privacy_after_commit_and_preserves_confirmed_settings() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    // Refuse CONNECT at the local proxy so no provider receives a token.
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let proxy = tokio::spawn(async move {
        let reject = Router::new().fallback(|| async { axum::http::StatusCode::BAD_GATEWAY });
        axum::serve(socket, reject).await.unwrap();
    });
    let mut accounts = Vec::new();
    for (platform, confirmed) in [("openai", "training_off"), ("antigravity", "privacy_set")] {
        for extra in [json!({"privacy_mode":confirmed}), json!({})] {
            accounts.push(json!({"name":platform,"platform":platform,"type":"oauth",
                "credentials":{"access_token":uuid::Uuid::now_v7().to_string(),"project_id":"fixture"},
                "extra":extra,"proxy_key":"local"}));
        }
    }
    let body = json!({"data":{"proxies":[{"name":"local","protocol":"http","host":"127.0.0.1","port":port,"proxy_key":"local"}],"accounts":accounts}});
    let response = api(&app, "POST", DATA, Some(body.clone()), jwt).await;
    assert_eq!(response.1["data"]["account_created"], 4);
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let rows = api(&app, "GET", LIST, None, jwt).await.1;
            assert_eq!(rows["data"]["total"], 2);
            let mut states: Vec<_> = rows["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|r| r["extra"]["privacy_mode"].as_str())
                .collect();
            states.sort_unstable();
            if states == ["training_off", "training_set_failed"] {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("both privacy outcomes recorded");
    assert_eq!(api(&app, "POST", DATA, Some(body), jwt).await, response);
    let proxy_id: String =
        sqlx::query_scalar("SELECT id FROM current_upstream_proxies WHERE name='local'")
            .fetch_one(&db)
            .await
            .unwrap();
    let mut single = json!({"name":"single","platform":"openai","type":"oauth","proxy_id":proxy_id,
        "credentials":{"access_token":uuid::Uuid::now_v7()}});
    let (status, result) = api(&app, "POST", LIST, Some(single.clone()), jwt).await;
    assert_eq!(status, 200);
    let single_id = result["data"]["id"].as_str().unwrap();
    single["name"] = "batch".into();
    let (status, batch) = api(
        &app,
        "POST",
        "admin/accounts/batch",
        Some(json!({"accounts":[single]})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let batch_id = batch["data"]["results"][0]["id"].as_str().unwrap();
    for id in [single_id, batch_id] {
        let path = format!("{LIST}/{id}");
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let row = api(&app, "GET", &path, None, jwt).await.1;
                if row["data"]["extra"]["privacy_mode"] == "training_set_failed" {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("OpenAI privacy result after creation");
    }
    proxy.abort();
}

#[tokio::test]
async fn openai_creation_recovers_the_committed_account_and_replays_the_finished_response() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        sync::Notify,
    };

    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let server = tokio::spawn({
        let (started, release, calls) = (started.clone(), release.clone(), calls.clone());
        async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (started, release, calls) = (started.clone(), release.clone(), calls.clone());
                tokio::spawn(async move {
                    let mut connection = BufReader::new(socket);
                    let mut line = String::new();
                    connection.read_line(&mut line).await.unwrap();
                    if line.starts_with("CONNECT chatgpt.com:443 ")
                        && matches!(calls.fetch_add(1, Ordering::SeqCst), 0 | 2)
                    {
                        started.notify_one();
                        release.notified().await;
                    }
                    let _ = connection.get_mut().write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                });
            }
        }
    });
    let (status, proxy) = api(
        &app,
        "POST",
        "admin/proxies",
        Some(json!({"name":"local fixture","host":"127.0.0.1",
        "port":port,"protocol":"http"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let form = json!({"platform":"openai","type":"oauth","name":"privacy receipt","group_ids":[],
        "credentials":{"access_token":uuid::Uuid::now_v7()},"proxy_id":proxy["data"]["id"],"extra":{"privacy_mode":"training_off"}});
    let post = async |router: Router, form: Value| {
        let req = Request::post("/api/v1/admin/accounts")
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("content-type", "application/json")
            .header("idempotency-key", "privacy-creation")
            .body(Body::from(form.to_string()))
            .unwrap();
        let response = router.oneshot(req).await.unwrap();
        let status = response.status().as_u16();
        let replay = response.headers().contains_key("x-idempotency-replayed");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        (status, replay, body)
    };
    sqlx::query("CREATE TRIGGER stop_final_receipt BEFORE UPDATE OF sealed_response ON proxy_create_receipts
        BEGIN SELECT RAISE(ABORT,'fixture final write'); END").execute(&db).await.unwrap();
    let overlapping = async {
        started.notified().await;
        let (code, _, body) = post(app.clone(), form.clone()).await;
        assert_eq!(
            (code, body["reason"].as_str()),
            (409, Some("IDEMPOTENCY_IN_PROGRESS"))
        );
        let mut changed = form.clone();
        changed["name"] = "changed".into();
        let (code, _, body) = post(app.clone(), changed).await;
        assert_eq!(
            (code, body["reason"].as_str()),
            (409, Some("IDEMPOTENCY_KEY_CONFLICT"))
        );
        release.notify_one();
    };
    let ((code, _, _), ()) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(post(app.clone(), form.clone()), overlapping)
    })
    .await
    .unwrap();
    assert_eq!(code, 503);
    let id: String = sqlx::query_scalar("SELECT account_id FROM account_create_privacy")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &format!("{LIST}/{id}"), None, jwt).await.1["data"]["extra"]["privacy_mode"],
        "training_off"
    );
    sqlx::raw_sql(
        "DROP TRIGGER stop_final_receipt; UPDATE account_create_privacy SET lease_until=0",
    )
    .execute(&db)
    .await
    .unwrap();
    drop(app);
    let restarted = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let (code, replay, original) = post(restarted.clone(), form.clone()).await;
    assert_eq!((code, replay), (200, false));
    assert_eq!(original["data"]["id"], id);
    assert_eq!(
        original["data"]["extra"]["privacy_mode"],
        "training_set_failed"
    );
    let path = format!("{LIST}/{id}");
    assert_eq!(
        api(&restarted, "GET", &path, None, jwt).await.1["data"]["extra"]["privacy_mode"],
        "training_set_failed"
    );
    assert_eq!(
        api(
            &restarted,
            "PUT",
            &path,
            Some(json!({"name":"edited"})),
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(
        post(restarted.clone(), form.clone()).await,
        (200, true, original)
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM account_create_privacy)")
        .fetch_one(&db).await.unwrap(),(1,0));
    let mut keyless = form;
    keyless["name"] = "disconnected".into();
    let disconnected = tokio::spawn({
        let router = restarted.clone();
        let token = jwt.unwrap().to_owned();
        async move { api(&router, "POST", LIST, Some(keyless), Some(&token)).await }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    disconnected.abort();
    release.notify_one();
    let other: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='disconnected'")
            .fetch_one(&db)
            .await
            .unwrap();
    let path = format!("{LIST}/{other}");
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let row = api(&restarted, "GET", &path, None, jwt).await.1;
            if row["data"]["extra"]["privacy_mode"] == "training_set_failed" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("disconnected creator completed");
    server.abort();
}

#[tokio::test]
async fn manual_privacy_requires_authorized_oauth_account_and_saved_token() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    for (platform, kind, msg) in [
        (
            "antigravity",
            "oauth",
            "Cannot set privacy: missing access_token",
        ),
        (
            "openai",
            "oauth",
            "Cannot set privacy: missing access_token",
        ),
        (
            "gemini",
            "oauth",
            "Only OpenAI and Antigravity OAuth accounts support privacy setting",
        ),
        (
            "openai",
            "apikey",
            "Only OAuth accounts support privacy setting",
        ),
    ] {
        let (status,account)=api(&app,"POST",LIST,Some(json!({"name":"fixture","platform":platform,"type":kind,"credentials":{},"extra":{"privacy_mode":"privacy_set"}})),jwt).await;
        if platform != "openai" {
            assert_eq!(status, 400);
            assert!(account["data"]["id"].is_null());
            continue;
        }
        assert_eq!(status, 200);
        let path = format!(
            "{LIST}/{}/set-privacy",
            account["data"]["id"].as_str().unwrap()
        );
        assert_eq!(
            api(&app, "POST", &path, None, member["access_token"].as_str())
                .await
                .0,
            403
        );
        let (status, body) = api(&app, "POST", &path, None, jwt).await;
        assert_eq!((status, body["message"].as_str()), (400, Some(msg)));
    }
}

#[tokio::test]
async fn archived_antigravity_refresh_reports_missing_without_warning() {
    check_archived_refresh("antigravity", "oauth").await;
}

async fn check_archived_refresh(platform: &str, kind: &str) {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let id=archive_row(&app,&db,jwt,json!({"name":"archived","platform":platform,"type":kind,"credentials":{"access_token":uuid::Uuid::now_v7()}})).await;
    let state = async || {
        sqlx::query_as::<_, (Vec<u8>, String, String)>(
            "SELECT envelope,status,updated_at FROM upstream_account_data WHERE account_id=?",
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let before = state().await;
    assert_eq!(
        api(&app, "POST", &format!("{LIST}/{id}/refresh"), None, jwt)
            .await
            .0,
        404
    );
    let (code, result) = api(
        &app,
        "POST",
        "admin/accounts/batch-refresh",
        Some(json!({"account_ids":[id]})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["failed"], 1);
    assert_eq!(result["data"]["success"], 0);
    assert_eq!(result["data"]["warnings"], Value::Null);
    assert_eq!(
        result["data"]["errors"],
        json!([{"account_id":id,"error":"account not found"}])
    );
    assert!(before == state().await);
}

// Retired provider routes must be absent even to an administrator. Check the raw body
// so an HTML fallback or a provider-specific error cannot masquerade as absence.
pub(super) struct RetiredRoutes<'a> {
    app: &'a Router,
    pub(super) admin: String,
    member: String,
}
impl<'a> RetiredRoutes<'a> {
    pub(super) async fn new(app: &'a Router) -> Self {
        let member = login(app, "b").await;
        let admin = login(app, "a").await;
        Self {
            app,
            admin: admin["access_token"].as_str().unwrap().to_owned(),
            member: member["access_token"].as_str().unwrap().to_owned(),
        }
    }
    pub(super) async fn check(&self, method: &str, path: &str, payload: Option<Value>) {
        let app = self.app;
        for token in [None, Some(&self.member), Some(&self.admin)] {
            let mut req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"));
            if let Some(jwt) = token {
                req = req.header("authorization", format!("Bearer {jwt}"));
            }
            let body = if let Some(value) = &payload {
                req = req.header("content-type", "application/json");
                Body::from(value.to_string())
            } else {
                Body::empty()
            };
            let response = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
            assert_eq!(response.status(), 404, "{method} {path}");
            assert!(
                to_bytes(response.into_body(), 4096)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

#[tokio::test]
async fn antigravity_exchange_requires_a_live_session() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let path = "admin/antigravity/oauth/exchange-code";
    let body = json!({"session_id":"absent","state":"fixture-state","code":"fixture-code"});
    retired.check("POST", path, Some(body.clone())).await;
    sqlx::query(
        "INSERT INTO antigravity_oauth_sessions(session_id,envelope,expires_at) VALUES('absent',zeroblob(8),unixepoch()+3600)",
    )
    .execute(&db)
    .await
    .unwrap();
    retired.check("POST", path, Some(body)).await;
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM antigravity_oauth_sessions WHERE session_id='absent' AND envelope=zeroblob(8) AND expires_at>unixepoch()").fetch_one(&db).await.unwrap(),1);
}

#[tokio::test]
async fn antigravity_refresh_rejects_unauthorized_and_invalid_input() {
    let (_dir, app, _) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    for body in [
        json!({}),
        json!({"refresh_token":""}),
        json!({"refresh_token":123}),
        json!({"refresh_token":"fixture"}),
    ] {
        retired
            .check("POST", "admin/antigravity/oauth/refresh-token", Some(body))
            .await;
    }
}

#[tokio::test]
async fn antigravity_start_requires_admin_and_checks_request_body_before_issuing_a_session() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    for body in [json!({}), json!({"proxy_id":42})] {
        retired
            .check("POST", "admin/antigravity/oauth/auth-url", Some(body))
            .await;
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM antigravity_oauth_sessions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn archived_google_one_tier_cannot_be_refreshed() {
    let (_dir, app, db) = fixture().await;
    let routes = RetiredRoutes::new(&app).await;
    let jwt = Some(routes.admin.as_str());
    let id=archive_row(&app,&db,jwt,json!({"name":"archived","platform":"gemini","type":"oauth","credentials":{"oauth_type":"google_one","tier_id":"ai_premium","access_token":uuid::Uuid::now_v7()}})).await;
    routes
        .check("POST", &format!("{LIST}/{id}/refresh-tier"), None)
        .await;
    for (token, expected) in [(None, 401), (Some(routes.member.as_str()), 403), (jwt, 405)] {
        let (status, _) = api(
            &app,
            "POST",
            "admin/accounts/batch-refresh-tier",
            Some(json!({"account_ids":[id]})),
            token,
        )
        .await;
        assert_eq!(status, expected);
    }
    let (_, doc) = api(&app, "GET", &format!("{DATA}?ids={id}"), None, jwt).await;
    assert_eq!(
        doc["data"]["accounts"][0]["credentials"]["tier_id"],
        "ai_premium"
    );
}

#[tokio::test]
async fn anthropic_refresh_with_missing_token_leaves_both_account_types_unchanged() {
    for kind in ["oauth", "setup-token"] {
        check_archived_refresh("anthropic", kind).await;
    }
}

#[tokio::test]
async fn batch_refresh_counts_missing_rows_and_deduplicates_existing_accounts() {
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let path = "admin/accounts/batch-refresh";
    let (status, doc) = api(
        &app,
        "POST",
        LIST,
        Some(json!({"name":"static","platform":"openai","type":"apikey","credentials":{}})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let id = doc["data"]["id"].as_str().unwrap();
    let missing = uuid::Uuid::now_v7().to_string();
    let input = json!({"account_ids":[id,&missing,id,&missing,""]});
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(input.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (code, doc) = api(&app, "POST", path, Some(input), jwt).await;
    assert_eq!(code, 200);
    let errors = doc["data"]["errors"].as_array().unwrap();
    assert_eq!(doc["data"]["total"], 5);
    assert_eq!(doc["data"]["success"], 0);
    assert_eq!(doc["data"]["failed"], 4);
    assert_eq!(errors.len(), 4);
    assert_eq!(
        errors[0],
        json!({"account_id":missing,"error":"account not found"})
    );
    assert_eq!(errors[1], errors[0]);
    assert_eq!(
        errors[2],
        json!({"account_id":"","error":"account not found"})
    );
    assert_eq!(errors[3]["account_id"], id);
    assert!(errors[3]["error"].as_str().unwrap().contains("NOT_OAUTH"));
    assert_eq!(doc["data"]["warnings"], Value::Null);
    assert_eq!(
        api(&app, "POST", path, Some(json!({"account_ids":[]})), jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(
            &app,
            "POST",
            path,
            Some(json!({"account_ids":[id,"invalid-uuid"]})),
            jwt
        )
        .await
        .0,
        500
    );
}

#[tokio::test]
async fn account_refresh_rejects_ineligible_accounts_before_contacting_a_provider() {
    let (_dir, app, _db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let missing = format!("{LIST}/{}/refresh", uuid::Uuid::now_v7());
    assert_eq!(api(&app, "POST", &missing, None, None).await.0, 401);
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "POST",
            &missing,
            None,
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, body) = api(&app, "POST", &missing, None, jwt).await;
    assert_eq!(
        (status, body["message"].as_str()),
        (404, Some("Account not found"))
    );
    let (status, doc) = api(
        &app,
        "POST",
        LIST,
        Some(json!({"name":"key","type":"apikey","platform":"openai","credentials":{}})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let id = doc["data"]["id"].as_str().unwrap();
    let denied = api(&app, "POST", &format!("{LIST}/{id}/refresh"), None, jwt).await;
    assert_eq!(
        (denied.0, denied.1["reason"].as_str()),
        (400, Some("NOT_OAUTH"))
    );
}

#[tokio::test]
async fn gemini_exchange_rejects_missing_or_expired_sessions_before_reading_private_data() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let body = json!({"session_id":"fixture","code":"synthetic-code","state":"synthetic-state","oauth_type":"ai_studio"});
    let path = "admin/gemini/oauth/exchange-code";
    retired.check("POST", path, Some(body.clone())).await;
    sqlx::query("INSERT INTO gemini_oauth_sessions(session_id,envelope,expires_at) VALUES('fixture',zeroblob(8),unixepoch()-1)")
        .execute(&db)
        .await
        .unwrap();
    retired.check("POST", path, Some(body)).await;
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM gemini_oauth_sessions WHERE session_id='fixture' AND envelope=zeroblob(8) AND expires_at<unixepoch()").fetch_one(&db).await.unwrap(),1);
}

#[tokio::test]
async fn gemini_oauth_start_requires_an_admin_and_rejects_unknown_modes() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    retired
        .check("GET", "admin/gemini/oauth/capabilities", None)
        .await;
    for mode in ["other", "code_assist", "google_one", "ai_studio"] {
        retired
            .check(
                "POST",
                "admin/gemini/oauth/auth-url",
                Some(json!({"oauth_type":mode})),
            )
            .await;
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM gemini_oauth_sessions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn reauthorization_merges_credentials_and_restores_account_state() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let seed = json!({"name":"reauth","platform":"openai","type":"oauth",
        "credentials":{"access_token":"fixture-old","model_mapping":{"client":"model"}},
        "extra":{"quota_limit":17,"privacy_mode":"training_off"},"priority":3});
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[seed],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='reauth'")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET status='error',rate_limit_reset_at=2147483647,temp_unschedulable_until=2147483647 WHERE account_id=?").bind(&id).execute(&db).await.unwrap();
    let path = format!("{LIST}/{id}/apply-oauth-credentials");
    let result = api(&app,"POST",&path,Some(json!({"type":"setup-token","credentials":{"access_token":"fixture-rotated","cookie":"fixture-residue"},
        "extra":{"openai_long_context_billing_enabled":true},"priority":99})),jwt).await;
    assert_eq!(result.0, 200);
    let row = &result.1["data"];
    assert_eq!(row["status"], "active");
    assert_eq!(row["type"], "setup-token");
    let (status, exported) = api(&app, "GET", &format!("{DATA}?ids={id}"), None, jwt).await;
    assert_eq!(status, 200);
    let saved = &exported["data"]["accounts"][0];
    assert_eq!(saved["extra"]["quota_limit"], 17);
    assert_eq!(saved["credentials"]["access_token"], "fixture-rotated");
    assert!(saved["credentials"].get("cookie").is_none());
    assert_eq!(row["extra"]["privacy_mode"], "training_off");
    assert_eq!(row["extra"]["openai_long_context_billing_enabled"], true);
    assert_eq!(row["priority"], 3);
    assert!(!result.1.to_string().contains("fixture-rotated"));
    assert!(!result.1.to_string().contains("fixture-residue"));
    assert!(sqlx::query_scalar::<_,bool>("SELECT rate_limit_reset_at IS NULL AND temp_unschedulable_until IS NULL FROM upstream_account_data WHERE account_id=?").bind(id).fetch_one(&db).await.unwrap());
    let full = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    let limited = issue_admin_key(
        &app,
        jwt,
        json!({"rules":[{
        "include_ungrouped":true,"platforms":["openai"],"account_types":["setup-token"],
        "permissions":["accounts.credentials"]}]}),
    )
    .await;
    let send = async |key: &str, method: &str, path: &str, body: Value| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}"))
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        if status == 404 && bytes.is_empty() {
            return (status, Value::Null);
        }
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        (status, body)
    };
    let form = json!({"type":"oauth","credentials":{}});
    assert_eq!(send(&limited, "POST", &path, form.clone()).await.0, 403);
    let back = send(&full, "POST", &path, form).await;
    assert_eq!(back.0, 200);
    assert_eq!(back.1["data"]["type"], "oauth");
    assert!(!back.1.to_string().contains("fixture-rotated"));
    assert_eq!(
        back.1["data"]["credentials"]["model_mapping"],
        json!({"client":"model"})
    );
    for path in [
        "admin/gemini/oauth/auth-url",
        "admin/gemini/oauth/exchange-code",
        "admin/antigravity/oauth/auth-url",
        "admin/antigravity/oauth/exchange-code",
        "admin/antigravity/oauth/refresh-token",
    ] {
        for key in [&limited, &full] {
            assert_eq!(
                send(key, "POST", path, json!(false)).await,
                (404, Value::Null)
            );
        }
    }
    for key in [&limited, &full] {
        assert_eq!(
            send(key, "GET", "admin/gemini/oauth/capabilities", Value::Null).await,
            (404, Value::Null)
        );
    }
    for active in [
        "admin/openai/generate-auth-url",
        "admin/openai/exchange-code",
        "admin/openai/refresh-token",
    ] {
        assert_eq!(
            send(&limited, "POST", active, json!(false)).await.0,
            403,
            "{active}"
        );
        assert_eq!(
            send(
                &full,
                "POST",
                active,
                json!({"proxy_id":uuid::Uuid::now_v7()})
            )
            .await
            .0,
            400,
            "{active}"
        );
    }
    sqlx::query("UPDATE scoped_admin_api_keys SET enabled=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        send(&full, "POST", "admin/openai/exchange-code", json!(false))
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn reauthorization_rejects_invalid_billing_and_credentials_on_shadows() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let req = json!({"type":"oauth","credentials":{"access_token":"synthetic"}});
    for kind in ["apikey", "oauth"] {
        let (status, doc) = api(
            &app,
            "POST",
            LIST,
            Some(json!({"name":"parent","platform":"openai","type":kind,"credentials":{}})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let id = doc["data"]["id"].as_str().unwrap();
        let path = format!("{LIST}/{id}/apply-oauth-credentials");
        if kind == "apikey" {
            let (status, doc) = api(&app, "POST", &path, Some(req.clone()), jwt).await;
            assert_eq!((status, doc["reason"].as_str()), (400, Some("NOT_OAUTH")));
            continue;
        }
        let envelope = || {
            sqlx::query_scalar::<_, Vec<u8>>(
                "SELECT envelope FROM upstream_account_data WHERE account_id=?",
            )
            .bind(id)
            .fetch_one(&db)
        };
        let before = envelope().await.unwrap();
        let mut invalid = req.clone();
        invalid["extra"] = json!({"openai_long_context_billing_enabled":"true"});
        let (status, doc) = api(&app, "POST", &path, Some(invalid), jwt).await;
        assert_eq!(
            (status, doc["reason"].as_str()),
            (400, Some("OPENAI_LONG_CONTEXT_BILLING_INVALID"))
        );
        assert_eq!(before, envelope().await.unwrap());
        let mut invalid_forwarding = req.clone();
        invalid_forwarding["credentials"]["model_forwarding"] = json!({"alias":"gpt-5.4"});
        let (status, doc) = api(&app, "POST", &path, Some(invalid_forwarding), jwt).await;
        assert_eq!(
            (status, doc["reason"].as_str()),
            (400, Some("MODEL_RETIRED"))
        );
        assert_eq!(before, envelope().await.unwrap());
        let (status, shadow) = api(
            &app,
            "POST",
            &format!("{LIST}/{id}/shadow"),
            Some(json!({})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let child = shadow["data"]["id"].as_str().unwrap();
        let (status, doc) = api(
            &app,
            "POST",
            &format!("{LIST}/{child}/apply-oauth-credentials"),
            Some(req.clone()),
            jwt,
        )
        .await;
        assert_eq!(
            (status, doc["reason"].as_str()),
            (400, Some("SPARK_SHADOW_NO_CREDENTIALS"))
        );
    }
}

#[tokio::test]
async fn duplicate_copies_configuration_and_recovers_the_same_paused_account() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let group = "00000000-0000-7000-8000-000000000001";
    let secret = uuid::Uuid::now_v7().to_string();
    let (status, created) = api(&app,"POST",LIST,Some(json!({"name":"source","platform":"openai","type":"apikey","credentials":{"api_key":secret},"extra":{"quota_used":19,"quota_limit":50,"anti_degrade":{"enabled":true,"mode":"mode1"},"protection_scope":"legacy"},"group_ids":[group]})),jwt).await;
    assert_eq!(status, 200);
    assert_eq!(created["data"]["protection_mode"], "generic");
    assert_eq!(created["data"]["concurrency"], 16);
    let source = created["data"]["id"].as_str().unwrap();
    let disabled = api(
        &app,
        "PUT",
        &format!("{LIST}/{source}/anti-degrade"),
        Some(json!({"enabled":false,"confirm_disable":true})),
        jwt,
    )
    .await;
    assert_eq!(disabled.0, 200);
    assert_eq!(disabled.1["data"]["protection_mode"], "disabled");
    sqlx::query("UPDATE upstream_account_groups SET priority=37 WHERE account_id=?")
        .bind(source)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("/api/v1/{LIST}/{source}/duplicate");
    let copy = || async {
        let req = Request::post(&path)
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("idempotency-key", "copy-attempt")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), 200);
        let replay = response.headers().contains_key("x-idempotency-replayed");
        let body = to_bytes(response.into_body(), 65536).await.unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert!(!value.to_string().contains(&secret));
        (value["data"].clone(), replay)
    };
    let (first, second) = tokio::join!(copy(), copy());
    assert_eq!(first.0, second.0);
    assert_ne!(first.1, second.1);
    let account = &first.0;
    let id = account["id"].as_str().unwrap();
    assert_ne!(id, source);
    assert_eq!(account["name"], "source (Copy)");
    assert_eq!(account["status"], "active");
    assert_eq!(account["protection_mode"], "generic");
    assert_eq!(account["concurrency"], 16);
    assert_eq!(account["schedulable"], false);
    assert_eq!(account["quota_limit"], 50);
    assert_ne!(account["quota_used"], 19);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT priority FROM upstream_account_groups WHERE account_id=? AND group_id=?"
        )
        .bind(id)
        .bind(group)
        .fetch_one(&db)
        .await
        .unwrap(),
        37
    );
    sqlx::query("UPDATE proxy_create_receipts SET expires_at=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(copy().await.0["id"], id);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );

    let full = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    let restricted = issue_admin_key(&app, jwt, json!({"rules":[{
        "permissions":["accounts.create"],"group_ids":[group],"platforms":["openai"],"account_types":["apikey"]
    }]})).await;
    let key_copy = async |credential: &str, operation: &str| {
        let req = Request::post(&path)
            .header("x-api-key", credential)
            .header("idempotency-key", operation)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        let status = response.status().as_u16();
        let replay = response.headers().contains_key("x-idempotency-replayed");
        let recovered = response.headers().contains_key("x-idempotency-recovered");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        (status, replay, recovered, body["data"]["id"].clone())
    };
    assert_eq!(key_copy(&restricted, "copy-attempt").await.0, 403);
    let (status, replay, recovered, own_id) = key_copy(&full, "copy-attempt").await;
    assert_eq!((status, replay, recovered), (200, false, false));
    assert_ne!(own_id, account["id"]);
    assert_eq!(
        key_copy(&full, "copy-attempt").await,
        (200, true, false, own_id.clone())
    );
    // The pinned handler recovers a committed copy even while the old
    // coordinator still advertises an in-flight operation.
    use sha2::{Digest, Sha256};
    let fingerprint = Sha256::digest(format!(
        "POST\n/api/v1/admin/accounts/:id/duplicate\nadmin:a\n{}",
        json!({"account_id":source})
    ));
    sqlx::query("INSERT INTO legacy_account_duplicate_receipts(scope,key_hash,fingerprint,status,expires_us)
        VALUES('admin.accounts.duplicate',?,?,'processing',(unixepoch()+600)*1000000)")
        .bind(hex::encode(Sha256::digest(b"copy-attempt"))).bind(hex::encode(fingerprint)).execute(&db).await.unwrap();
    let req = Request::post(&path)
        .header("authorization", format!("Bearer {}", jwt.unwrap()))
        .header("idempotency-key", "copy-attempt")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["x-idempotency-recovered"], "true");
    let recovered: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(recovered["data"]["id"], id);
    let key_id = full
        .strip_prefix("adm_sc_")
        .unwrap()
        .split_once('_')
        .unwrap()
        .0;
    let policy: String = sqlx::query_scalar("SELECT policy FROM scoped_admin_api_keys WHERE id=?")
        .bind(key_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let hash = |text: &str| hex::encode(Sha256::digest(text));
    let key_actor = format!("admin-key:{key_id}:{}", hash(&policy));
    let key_scope = format!(
        "scoped-admin:{}",
        hash(&format!("admin.accounts.duplicate\0{key_actor}"))
    );
    let key_fp = hash(&format!(
        "POST\n/api/v1/admin/accounts/:id/duplicate\n{key_actor}\n{}",
        json!({"account_id":source})
    ));
    sqlx::query(
        "INSERT INTO legacy_scoped_admin_receipts(scope,key_hash,fingerprint,expires_us)
        VALUES(?,?,?,(unixepoch()+600)*1000000)",
    )
    .bind(key_scope)
    .bind(hash("older-reservation"))
    .bind(key_fp)
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(key_copy(&full, "older-reservation").await.0, 503);
    // Make the coordinator unavailable; only an already committed copy may be returned.
    sqlx::query("UPDATE proxy_create_receipts SET sealed_response=x'00'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        key_copy(&full, "copy-attempt").await,
        (200, false, true, own_id)
    );
    sqlx::query(
        "CREATE TRIGGER reject_copy_receipt BEFORE INSERT ON proxy_create_receipts
        BEGIN SELECT RAISE(ABORT,'fixture receipt unavailable'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(key_copy(&full, "new-attempt").await.0, 503);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        3
    );
}

#[tokio::test]
async fn single_account_proxy_edits_follow_parent_and_distinguish_omission_from_clear() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let bundle = json!({"data":{"proxies":[{"name":"fixture","protocol":"http","host":"127.0.0.1","port":1}],
        "accounts":[{"name":"parent","platform":"openai","type":"oauth","credentials":{"access_token":"synthetic"}}]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(bundle), jwt).await.1["data"]["account_created"],
        1
    );
    let parent: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let proxy: String = sqlx::query_scalar("SELECT id FROM upstream_proxies")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{parent}");
    let (code, doc) = api(
        &app,
        "POST",
        &format!("{path}/shadow"),
        Some(json!({})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    let child_path = format!("{LIST}/{}", doc["data"]["id"].as_str().unwrap());
    let put = |body| api(&app, "PUT", &path, Some(body), jwt);
    let (code, doc) = put(json!({"proxy_id":format!(" {proxy} ")})).await;
    assert_eq!(code, 200);
    assert_eq!(doc["data"]["proxy_id"], proxy);
    assert_eq!(
        put(json!({"notes":"kept"})).await.1["data"]["proxy_id"],
        proxy
    );
    assert_eq!(
        api(
            &app,
            "PUT",
            &child_path,
            Some(json!({"proxy_id":null})),
            jwt
        )
        .await
        .1["data"]["proxy_id"],
        proxy
    );
    assert!(
        put(json!({"proxy_id":uuid::Uuid::now_v7(),"notes":"discard"}))
            .await
            .0
            >= 400
    );
    let (code, doc) = put(json!({"proxy_id":null})).await;
    assert_eq!(code, 200);
    assert!(doc["data"]["proxy_id"].is_null());
    assert_eq!(doc["data"]["notes"], "kept");
    let (code, doc) = api(&app, "GET", &child_path, None, jwt).await;
    assert_eq!(code, 200);
    assert!(doc["data"]["proxy_id"].is_null());
}

#[tokio::test]
async fn single_account_scheduling_and_group_changes_commit_together() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (code, _) = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"accounts":[account("schedule")],"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'schedule','openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    // OpenAI OAuth retains zero when no generic protection cap is configured.
    let put = |input| api(&app, "PUT", &path, Some(input), jwt);
    let (status,doc)=put(json!({"concurrency":0,"priority":0,"status":"inactive","rate_multiplier":1.2345,"load_factor":7,"expires_at":2000000000,"auto_pause_on_expired":false,"group_ids":[group]})).await;
    assert_eq!(status, 200);
    let row = &doc["data"];
    assert_eq!(row["concurrency"], 0);
    assert_eq!(row["priority"], 0);
    assert_eq!(row["status"], "inactive");
    assert_eq!(row["rate_multiplier"], json!(1.2345));
    assert_eq!(row["load_factor"], 7);
    assert_eq!(row["expires_at"], 2000000000_i64);
    assert_eq!(row["auto_pause_on_expired"], false);
    assert_eq!(row["group_ids"], json!([group]));
    assert_eq!(
        put(json!({"priority":8,"group_ids":[uuid::Uuid::now_v7().to_string()]}))
            .await
            .0,
        404
    );
    let (status, doc) =
        put(json!({"load_factor":-1,"expires_at":0,"group_ids":[],"concurrency":null})).await;
    assert_eq!(status, 200);
    assert_eq!(doc["data"]["group_ids"], json!([]));
    assert!(doc["data"]["load_factor"].is_null() && doc["data"]["expires_at"].is_null());
    assert_eq!(doc["data"]["priority"], 0);
    assert_eq!(doc["data"]["concurrency"], 0);
}

#[tokio::test]
async fn login_records_are_normalized_redacted_and_audited() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let row = account("stored");
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[row],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    let read = format!("{path}/login-credentials");
    let put = |credentials| {
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"credentials":credentials})),
            jwt,
        )
    };
    let password = uuid::Uuid::now_v7().to_string();
    let secret = totp_rs::Secret::Raw(uuid::Uuid::now_v7().as_bytes().to_vec())
        .to_encoded()
        .to_string();
    let uri = format!(
        "otpauth://totp/demo?secret={}&period=45&algorithm=SHA256",
        secret.to_lowercase()
    );
    let (code, summary) =
        put(json!({"login_username":"fixture","login_password":password,"login_totp_secret":uri}))
            .await;
    assert_eq!(code, 200);
    assert_eq!(
        summary["data"]["credentials_status"]["has_login_password"],
        true
    );
    assert!(!summary.to_string().contains(&password));
    let (code, error) =
        put(json!({"login_password":"rejected","login_totp_secret":format!("{uri}&secret=x")}))
            .await;
    assert_eq!(code, 400);
    assert_eq!(error["reason"], "INVALID_ACCOUNT_TOTP");
    assert!(!error.to_string().contains(&secret.to_lowercase()));
    assert_eq!(
        put(json!({"login_username":null})).await.1["reason"],
        "INVALID_ACCOUNT_LOGIN"
    );
    assert_eq!(
        api(&app, "GET", &read, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let req = Request::builder()
        .uri(format!("/api/v1/{read}"))
        .header("authorization", format!("Bearer {}", jwt.unwrap()))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let doc: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(
        doc["data"],
        json!({"login_username":"fixture","login_password":password,"login_totp_secret":format!("otpauth://totp/demo?algorithm=SHA256&period=45&secret={secret}")})
    );
    let audit: (String,String) = sqlx::query_as("SELECT extra,request_body FROM audit_logs WHERE action='admin.accounts.login_credentials.read' AND status_code=200").fetch_one(&db).await.unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&audit.0).unwrap()["params"]["id"],
        id
    );
    assert!(audit.1.is_empty());
    let (code, cleared) = put(json!({"login_totp_secret":"  "})).await;
    assert_eq!(code, 200);
    assert!(
        cleared["data"]["credentials_status"]
            .get("has_login_totp_secret")
            .is_none()
    );
    assert_eq!(
        cleared["data"]["credentials_status"]["has_access_token"],
        true
    );
}

#[tokio::test]
async fn account_policy_editor_preserves_hidden_tokens_and_merges_bulk_changes() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let token = uuid::Uuid::now_v7().to_string();
    let (status, row) = api(
        &app,
        "POST",
        LIST,
        Some(json!({
            "name":"policy","platform":"openai","type":"oauth","credentials":{"access_token":token}
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let id = row["data"]["id"].as_str().unwrap();
    let path = format!("{LIST}/{id}");
    let put = |fields| api(&app, "PUT", &path, Some(json!({"credentials":fields})), jwt);
    let rules = json!([
        {"error_code":503,"duration_minutes":5,"keywords":["busy"],"scope":"model"},
        {"error_code":503,"duration_minutes":10,"keywords":["busy"],"scope":"account"}
    ]);
    let (status, enabled) = put(json!({"temp_unschedulable_enabled":true,
        "temp_unschedulable_rules":rules,"intercept_warmup_requests":true}))
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        enabled["data"]["credentials"]["temp_unschedulable_rules"],
        rules
    );
    assert_eq!(
        enabled["data"]["credentials_status"]["has_access_token"],
        true
    );
    assert!(!enabled.to_string().contains(&token));
    let bulk_path = format!("{LIST}/bulk-update");
    let bulk = |fields| {
        api(
            &app,
            "POST",
            &bulk_path,
            Some(json!({"account_ids":[id],"credentials":fields})),
            jwt,
        )
    };
    assert_eq!(bulk(json!({"intercept_warmup_requests":false,"custom_error_codes_enabled":true,"custom_error_codes":[500,503]})).await.1["data"]["success"],1);
    assert_eq!(
        bulk(json!({"intercept_warmup_requests":true,"custom_error_codes":[{}]}))
            .await
            .0,
        400
    );
    let (status, unchanged) = put(json!({})).await;
    assert_eq!(status, 200);
    let credentials = &unchanged["data"]["credentials"];
    assert_eq!(credentials["custom_error_codes"], json!([500, 503]));
    assert_eq!(credentials["temp_unschedulable_rules"], rules);
    assert_eq!(credentials["intercept_warmup_requests"], false);
    let (status, disabled) = put(json!({"temp_unschedulable_enabled":false})).await;
    assert_eq!(status, 200);
    assert!(
        disabled["data"]["credentials"]
            .get("temp_unschedulable_rules")
            .is_none()
    );
    assert_eq!(
        disabled["data"]["credentials_status"]["has_access_token"],
        true
    );
}

#[tokio::test]
async fn upstream_editor_retains_omitted_key_and_accepts_rotation() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let (status, row) = api(
        &app,
        "POST",
        LIST,
        Some(json!({
            "name":"relay","platform":"openai","type":"upstream",
            "credentials":{"base_url":"https://old.invalid","api_key":uuid::Uuid::now_v7()}
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let id = row["data"]["id"].as_str().unwrap();
    let path = format!("{LIST}/{id}");
    let put = |fields| api(&app, "PUT", &path, Some(json!({"credentials":fields})), jwt);
    let base_url = "https://new.invalid";
    let (status, edited) = put(json!({"base_url":base_url})).await;
    assert_eq!(status, 200);
    assert_eq!(edited["data"]["credentials"]["base_url"], base_url);
    assert_eq!(edited["data"]["credentials_status"]["has_api_key"], true);
    let tag = async || {
        sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT credential_tag FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let previous = tag().await;
    let replacement = uuid::Uuid::now_v7().to_string();
    let (status, rotated) = put(json!({"base_url":base_url,"api_key":replacement})).await;
    assert_eq!(status, 200);
    assert!(!rotated.to_string().contains(&replacement));
    assert_ne!(tag().await, previous);
}

#[tokio::test]
async fn openai_oauth_edit_preserves_unexposed_fields_and_rotates_secret_atomically() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut row = account("before");
    row["platform"] = "openai".into();
    row["credentials"]["organization_id"] = "fixture-org".into();
    row["credentials"]["plan_type"] = "free".into();
    let pack = |r: &Value| json!({"data":{"accounts":[r],"proxies":[]}});
    let import = |r: &Value| api(&app, "POST", DATA, Some(pack(r)), jwt);
    assert_eq!(import(&row).await.1["data"]["account_created"], 1);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let mapping = json!({"client-model":"upstream-model"});
    let (code, edited) =
        put(json!({"name":"edited","credentials":{"plan_type":"pro","model_mapping":mapping}}))
            .await;
    assert_eq!(code, 200);
    assert_eq!(edited["data"]["subscription_tier"], "pro");
    assert_eq!(edited["data"]["credentials"]["model_mapping"], mapping);
    assert!(edited["data"]["credentials"].get("access_token").is_none());
    row["credentials"]["plan_type"] = "pro".into();
    row["credentials"]["model_mapping"] = mapping;
    row["name"] = "duplicate-before-rotation".into();
    assert_eq!(import(&row).await.1["data"]["account_failed"], 1);
    let new_token = uuid::Uuid::now_v7().to_string();
    let (code, _) =
        put(json!({"name":"discard","credentials":{"access_token":new_token},"load_factor":10001}))
            .await;
    assert_eq!(code, 400);
    row["name"] = "duplicate-after-rejection".into();
    assert_eq!(import(&row).await.1["data"]["account_failed"], 1);
    let (code, edited) =
        put(json!({"credentials":{"access_token":new_token,"plan_type":"plus"}})).await;
    assert_eq!(code, 200);
    assert_eq!(edited["data"]["name"], "edited");
    assert_eq!(edited["data"]["subscription_tier"], "plus");
    assert!(edited["data"]["credentials"].get("model_mapping").is_none());
    assert!(!edited.to_string().contains(&new_token));
    row["credentials"]["access_token"] = new_token.into();
    row["credentials"]["plan_type"] = "plus".into();
    row["credentials"]
        .as_object_mut()
        .unwrap()
        .remove("model_mapping");
    row["name"] = "duplicate-after-rotation".into();
    assert_eq!(import(&row).await.1["data"]["account_failed"], 1);
}

#[tokio::test]
async fn partial_account_update_preserves_private_config_and_rolls_back_invalid_header() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut row = account("before");
    row["extra"] = json!({"privacy_mode":"fixture"});
    let (code, _) = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":[],"accounts":[row]}})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    let put = |body| api(&app, "PUT", &path, Some(body), jwt);
    let (code,doc)=put(json!({"name":"after","notes":"  note  ","extra":{"upstream_request_id_header":"  X-Trace  "}})).await;
    assert_eq!(code, 200);
    assert_eq!(doc["data"]["name"], "after");
    assert_eq!(doc["data"]["notes"], "note");
    assert_eq!(
        doc["data"]["extra"]["upstream_request_id_header"],
        "X-Trace"
    );
    assert_eq!(doc["data"]["extra"]["privacy_mode"], "fixture");
    assert_eq!(doc["data"]["credentials_status"]["has_access_token"], true);
    assert!(doc["data"]["credentials"].get("access_token").is_none());
    let (code, err) =
        put(json!({"name":"invalid","extra":{"upstream_request_id_header":"X:Bad"}})).await;
    assert_eq!(code, 400);
    assert_eq!(err["reason"], "INVALID_UPSTREAM_REQUEST_ID_HEADER");
    let (_, doc) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(doc["data"]["name"], "after");
    assert_eq!(
        doc["data"]["extra"]["upstream_request_id_header"],
        "X-Trace"
    );
    let (code, doc) = put(json!({"extra":{},"notes":""})).await;
    assert_eq!(code, 200);
    assert!(
        doc["data"]["extra"]
            .get("upstream_request_id_header")
            .is_none()
    );
    assert!(doc["data"]["notes"].is_null());
}

#[tokio::test]
async fn batch_probe_deduplicates_in_order_and_isolates_account_errors() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut row = account("probe");
    row["type"] = "apikey".into();
    row["credentials"] = json!({"api_key":uuid::Uuid::now_v7().to_string()});
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[row,account("oauth")],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let batch = |ids| {
        api(
            &app,
            "POST",
            "admin/accounts/upstream-billing-probe/batch",
            Some(json!({"account_ids":ids})),
            jwt,
        )
    };
    for invalid in [
        vec![],
        vec![ids[1].clone(); 21],
        vec![ids[1].clone(), String::new()],
    ] {
        assert_eq!(batch(invalid).await.0, 400);
    }
    let absent = uuid::Uuid::now_v7().to_string();
    let (code, result) = batch(vec![
        absent.clone(),
        ids[1].clone(),
        ids[0].clone(),
        ids[1].clone(),
    ])
    .await;
    assert_eq!(code, 200);
    let rows = result["data"]["results"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], json!({"account_id":absent,"error":"probe_failed"}));
    assert_eq!(rows[1]["account_id"], ids[1]);
    assert_eq!(rows[1]["snapshot"]["status"], "unsupported");
    assert_eq!(rows[1]["snapshot"]["failure_count"], 1);
    assert_eq!(rows[2]["account_id"], ids[0]);
    assert!(
        rows[2]["error"]
            .as_str()
            .unwrap()
            .contains("UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID")
    );
}

#[tokio::test]
async fn manual_probe_ignores_switches_and_persists_unsupported_snapshot() {
    if account_connection::isolated(
        "accounts::manual_probe_ignores_switches_and_persists_unsupported_snapshot",
        "1048576",
    ) {
        return;
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, Router::new()).await.unwrap();
    });
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut row = account("openai-probe");
    row["type"] = "apikey".into();
    row["credentials"] = json!({"api_key":uuid::Uuid::now_v7().to_string(),"base_url":origin});
    let original = row["credentials"].clone();
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[row],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    for n in [1, 2] {
        let (code, result) = api(
            &app,
            "POST",
            &format!("{path}/upstream-billing-probe"),
            None,
            jwt,
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(result["data"]["account_id"], id);
        let snapshot = &result["data"]["snapshot"];
        assert_eq!(snapshot["status"], "unsupported");
        assert_eq!(snapshot["failure_count"], n);
        let (_, detail) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(&detail["data"]["extra"]["upstream_billing_probe"], snapshot);
    }
    let issue = async |permission: &str| {
        issue_admin_key(
            &app,
            jwt,
            json!({"rules":[{"permissions":[permission],"include_ungrouped":true,
            "platforms":["openai"],"account_types":["apikey"]}]}),
        )
        .await
    };
    let writer = issue("accounts.credentials").await;
    let network = issue("accounts.network").await;
    let patch = async |key: &str, fields: Value| patch_credentials(&app, &path, key, fields).await;
    let rotation = json!({"api_key":uuid::Uuid::now_v7()});
    assert_eq!(patch(&network, rotation.clone()).await.0, 403);
    assert_eq!(
        patch(
            &writer,
            json!({"base_url":original["base_url"],"api_key":rotation["api_key"]})
        )
        .await
        .0,
        403
    );
    assert_eq!(patch(&writer, json!({"refresh_token":42})).await.0, 400);
    let saved = json!({"id":id,"status":"active"});
    let tag = || {
        sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT credential_tag FROM upstream_account_data WHERE account_id=?",
        )
        .bind(&id)
        .fetch_one(&db)
    };
    let prior_tag = tag().await.unwrap();
    assert_eq!(
        patch(&writer, json!({"api_key":original["api_key"]}))
            .await
            .1["data"],
        saved
    );
    assert_eq!(
        patch(&network, json!({"base_url":original["base_url"]}))
            .await
            .1["data"],
        saved
    );
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(
        detail["data"]["extra"]["upstream_billing_probe"]["failure_count"],
        2
    );
    assert!(tag().await.unwrap() == prior_tag);
    assert_eq!(patch(&writer, rotation).await.1["data"], saved);
    assert!(tag().await.unwrap() != prior_tag);
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert!(
        detail["data"]["extra"]
            .get("upstream_billing_probe")
            .is_none()
    );
    assert_eq!(
        detail["data"]["credentials"]["base_url"],
        original["base_url"]
    );
    assert_eq!(detail["data"]["credentials_status"]["has_api_key"], true);
    let (status, probe) = api(
        &app,
        "POST",
        &format!("{path}/upstream-billing-probe"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(probe["data"]["snapshot"]["failure_count"], 1);
    assert_eq!(
        patch(
            &network,
            json!({"base_url":"https://proxy.example.test/v1"})
        )
        .await
        .1["data"],
        saved
    );
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert!(
        detail["data"]["extra"]
            .get("upstream_billing_probe")
            .is_none()
    );
    assert_eq!(detail["data"]["credentials_status"]["has_api_key"], true);
    assert_eq!(
        patch(&writer, json!({"api_key":null})).await.1["data"],
        saved
    );
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert!(
        detail["data"]["credentials_status"]
            .get("has_api_key")
            .is_none()
    );
    server.abort();
}

#[tokio::test]
async fn probe_runner_settings_and_account_toggle_use_original_routes() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let settings = "admin/accounts/upstream-billing-probe/settings";
    let get = || api(&app, "GET", settings, None, jwt);
    assert_eq!(
        get().await.1["data"],
        json!({"enabled":true,"interval_minutes":30})
    );
    for (interval, expected) in [(5, 200), (4, 400), (1440, 200), (1441, 400)] {
        let (code, doc) = api(
            &app,
            "PUT",
            settings,
            Some(json!({"enabled":false,"interval_minutes":interval})),
            jwt,
        )
        .await;
        assert_eq!(code, expected);
        if expected == 400 {
            assert_eq!(doc["reason"], "INVALID_UPSTREAM_BILLING_PROBE_INTERVAL");
        }
    }
    assert_eq!(
        get().await.1["data"],
        json!({"enabled":false,"interval_minutes":1440})
    );
    let member = login(&app, "b").await;
    assert_eq!(
        api(&app, "GET", settings, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let mut eligible = account("eligible");
    eligible["type"] = "apikey".into();
    let rows = json!({"data":{"proxies":[],"accounts":[eligible,account("oauth")]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(rows), jwt).await.1["data"]["account_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{}", ids[0]);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"upstream_billing_rate_sync_enabled":true})),
            jwt
        )
        .await
        .0,
        200
    );
    let (code, off) = api(
        &app,
        "PUT",
        &format!("{path}/upstream-billing-probe"),
        Some(json!({"enabled":false})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(off["data"], json!({"account_id":ids[0],"enabled":false}));
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["extra"]["upstream_billing_rate_sync_enabled"],
        false
    );
    let (code, error) = api(
        &app,
        "PUT",
        &format!("{LIST}/{}/upstream-billing-probe", ids[1]),
        Some(json!({"enabled":false})),
        jwt,
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(error["reason"], "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID");
}

#[tokio::test]
async fn billing_switches_and_manual_rate_change_atomically() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut key = account("probe");
    key["type"] = "apikey".into();
    let mut other = key.clone();
    other["name"] = "ineligible".into();
    other["type"] = "oauth".into();
    other["credentials"] = json!({"access_token":uuid::Uuid::now_v7()});
    let (_, imported) = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":[],"accounts":[key,other]}})),
        jwt,
    )
    .await;
    assert_eq!(imported["data"]["account_created"], 2);
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM upstream_accounts ORDER BY name DESC")
            .fetch_all(&db)
            .await
            .unwrap();
    let path = format!("{LIST}/{}", ids[0]);
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let (code, enabled) = put(json!({"upstream_billing_rate_sync_enabled":true})).await;
    assert_eq!(code, 200);
    assert_eq!(
        enabled["data"]["extra"]["upstream_billing_probe_enabled"],
        true
    );
    assert_eq!(
        enabled["data"]["extra"]["upstream_billing_rate_sync_enabled"],
        true
    );
    let (code, conflict) = put(json!({"rate_multiplier":2,"name":"discard"})).await;
    assert_eq!(code, 409);
    assert_eq!(conflict["reason"], "UPSTREAM_BILLING_RATE_SYNC_CONFLICT");
    let (code, conflict) = put(
        json!({"upstream_billing_probe_enabled":false,"upstream_billing_rate_sync_enabled":true}),
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(
        conflict["reason"],
        "UPSTREAM_BILLING_RATE_SYNC_REQUIRES_PROBE"
    );
    let (code, conflict) = put(json!({"upstream_billing_probe_enabled":false,"extra":{"upstream_billing_probe_enabled":true}})).await;
    assert_eq!(code, 400);
    assert_eq!(
        conflict["reason"],
        "CONFLICTING_UPSTREAM_BILLING_PROBE_ENABLED"
    );
    let (code, cleared) = put(json!({"extra":{"upstream_billing_probe_enabled":false,"upstream_billing_rate_sync_enabled":true,"upstream_billing_probe":{"status":"fake"}},"rate_multiplier":2.125})).await;
    assert_eq!(code, 200);
    assert_eq!(cleared["data"]["name"], "probe");
    assert_eq!(cleared["data"]["rate_multiplier"], 2.125);
    assert_eq!(
        cleared["data"]["extra"]["upstream_billing_probe_enabled"],
        false
    );
    assert_eq!(
        cleared["data"]["extra"]["upstream_billing_rate_sync_enabled"],
        false
    );
    let (code, error) = api(
        &app,
        "PUT",
        &format!("{LIST}/{}", ids[1]),
        Some(json!({"upstream_billing_probe_enabled":true})),
        jwt,
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(error["reason"], "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID");
}

#[tokio::test]
async fn openai_key_capabilities_roundtrip_legacy_map_and_restore_defaults() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let legacy = json!({"embeddings":true,"chat_completions":false});
    let row = json!({"name":"caps","type":"apikey","platform":"openai","credentials":{"api_key":uuid::Uuid::now_v7().to_string(),"openai_capabilities":legacy}});
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[row],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["credentials"]["openai_capabilities"],
        legacy
    );
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let (code, edited) =
        put(json!({"credentials":{"openai_capabilities":["chat_completions"],"model_mapping":{}}}))
            .await;
    assert_eq!(code, 200);
    assert_eq!(
        edited["data"]["credentials"]["openai_capabilities"],
        json!(["chat_completions"])
    );
    let (code, cleared) = put(json!({"credentials":{"model_mapping":{}}})).await;
    assert_eq!(code, 200);
    assert!(
        cleared["data"]["credentials"]
            .get("openai_capabilities")
            .is_none()
    );
    assert_eq!(cleared["data"]["credentials_status"]["has_api_key"], true);
}

#[tokio::test]
async fn api_key_model_settings_roundtrip_without_reentering_the_secret() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    for platform in ["anthropic", "openai", "gemini"] {
        let secret = uuid::Uuid::now_v7().to_string();
        let old = json!({"alias":"old"});
        let row = json!({"name":platform,"type":"apikey","platform":platform,"credentials":{"api_key":secret,"model_mapping":old}});
        assert_eq!(
            api(
                &app,
                "POST",
                DATA,
                Some(json!({"data":{"accounts":[row],"proxies":[]}})),
                jwt
            )
            .await
            .1["data"]["account_created"],
            1
        );
        let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE platform=?")
            .bind(platform)
            .fetch_one(&db)
            .await
            .unwrap();
        let path = format!("{LIST}/{id}");
        let put = |v| api(&app, "PUT", &path, Some(v), jwt);
        let get = || api(&app, "GET", &path, None, jwt);
        if platform != "openai" {
            assert_eq!(get().await.0, 404);
            assert_eq!(
                put(json!({"credentials":{"model_mapping":{"alias":"new"}}}))
                    .await
                    .0,
                404
            );
            let archived = api(&app, "GET", &format!("{DATA}?ids={id}"), None, jwt).await;
            assert_eq!(archived.0, 200);
            let saved = &archived.1["data"]["accounts"][0]["credentials"];
            assert!(saved["api_key"] == secret && saved["model_mapping"] == old);
            continue;
        }
        assert_eq!(get().await.1["data"]["credentials"]["model_mapping"], old);
        let mut config =
            json!({"model_mapping":{"alias":"new"},"base_url":"https://example.invalid"});
        if platform == "openai" {
            config["compact_model_mapping"] = json!({"alias":"compact"});
            config["model_reasoning_efforts"] = json!({"alias":"high"});
        }
        let (code, edited) = put(json!({"credentials":config})).await;
        assert_eq!(code, 200);
        assert_eq!(edited["data"]["credentials"], config);
        assert_eq!(edited["data"]["credentials_status"]["has_api_key"], true);
        assert!(!edited.to_string().contains(&secret));
        assert_eq!(
            put(json!({"name":"discard","credentials":{"model_mapping":{"alias":true}}}))
                .await
                .0,
            400
        );
        let (_, unchanged) = get().await;
        assert_eq!(unchanged["data"]["credentials"], config);
        assert_eq!(unchanged["data"]["name"], platform);
        let (code, cleared) = put(json!({"credentials":{"model_mapping":{}}})).await;
        assert_eq!(code, 200);
        assert_eq!(cleared["data"]["credentials"], json!({"model_mapping":{}}));
    }
}

#[tokio::test]
async fn header_overrides_normalize_on_import_and_replace_on_edit() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut good = account("headers");
    good["platform"] = "openai".into();
    good["type"] = "apikey".into();
    good["credentials"] = json!({"api_key":uuid::Uuid::now_v7().to_string(),"header_override_enabled":true,"header_overrides":{" X-Demo ":" alpha ","X-Empty":" "}});
    let mut bad = good.clone();
    bad["credentials"]["header_overrides"] = json!({"Authorization":"never-forward"});
    let (code, imported) = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"accounts":[bad,good],"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(imported["data"]["account_failed"], 1);
    assert_eq!(imported["data"]["account_created"], 1);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    let get = || api(&app, "GET", &path, None, jwt);
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    assert_eq!(
        get().await.1["data"]["credentials"]["header_overrides"],
        json!({"x-demo":"alpha","x-empty":""})
    );
    assert_eq!(
        get().await.1["data"]["extra"]["openai_long_context_billing_enabled"],
        false
    );
    let (code, error) = put(
        json!({"name":"discard","credentials":{"header_overrides":{"X-Demo":"a","x-demo":"b"}}}),
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(error["reason"], "INVALID_HEADER_OVERRIDE");
    assert_eq!(get().await.1["data"]["name"], "headers");
    let (code, updated) = put(
        json!({"credentials":{"header_override_enabled":true,"header_overrides":{"X-Next":" b "}}}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(
        updated["data"]["credentials"]["header_overrides"],
        json!({"x-next":"b"})
    );
    let (code, cleared) = put(json!({"credentials":{"base_url":"https://example.invalid"}})).await;
    assert_eq!(code, 200);
    assert!(
        cleared["data"]["credentials"]
            .get("header_overrides")
            .is_none()
    );
    assert_eq!(cleared["data"]["credentials_status"]["has_api_key"], true);
}

#[tokio::test]
async fn imported_account_forwarding_is_normalized_and_conflicts_survive_reformatting() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut valid = account("forwarding");
    valid["platform"] = json!("openai");
    valid["credentials"]["model_forwarding"] = json!({" alias-* ":" target "});
    let mut invalid = valid.clone();
    invalid["credentials"]["model_forwarding"] = json!({"alias":"retired/gpt-5.5"});
    let pack = |rows: Vec<Value>| json!({"data":{"proxies":[],"accounts":rows}});
    let import = |v| api(&app, "POST", DATA, Some(v), jwt);
    let request = pack(vec![valid.clone(), invalid]);
    let (status, receipt) = import(request.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(receipt["data"]["account_created"], 1);
    assert_eq!(receipt["data"]["account_failed"], 1);
    assert_eq!(import(request).await.1, receipt);
    valid["credentials"]["model_forwarding"] = json!({"alias-*":"target"});
    valid["name"] = json!("duplicate");
    assert_eq!(
        import(pack(vec![valid])).await.1["data"]["account_failed"],
        1
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(ids.len(), 1);
    let (_, detail) = api(&app, "GET", &format!("{LIST}/{}", ids[0]), None, jwt).await;
    assert_eq!(
        detail["data"]["credentials"]["model_forwarding"],
        json!({"alias-*":"target"})
    );
}

#[tokio::test]
async fn account_bundle_normalizes_login_records_and_rejects_invalid_rows() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut good = account("valid");
    let canonical = data_encoding::BASE32_NOPAD.encode(uuid::Uuid::now_v7().as_bytes());
    let password = uuid::Uuid::now_v7().to_string();
    good["credentials"]["login_totp_secret"] = canonical.to_lowercase().into();
    good["credentials"]["login_password"] = password.clone().into();
    let mut invalid = account("bad secret");
    invalid["credentials"]["login_totp_secret"] = format!("!{canonical}").into();
    let mut invalid_type = account("bad username");
    invalid_type["credentials"]["login_username"] = Value::Null;
    let mut oversized = account("bad password");
    oversized["credentials"]["login_password"] = "a".repeat(4097).into();
    let pack = |rows: Vec<Value>| json!({"data":{"proxies":[],"accounts":rows}});
    let request = pack(vec![invalid, good.clone(), invalid_type, oversized]);
    let import = |request: Value| api(&app, "POST", DATA, Some(request), jwt);
    let (code, result) = import(request.clone()).await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["account_created"], 1);
    assert_eq!(result["data"]["account_failed"], 3);
    let errors = result["data"]["errors"].as_array().unwrap();
    let failed_rows: Vec<_> = errors.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(failed_rows, ["#1", "#3", "#4"]);
    assert!(!result.to_string().contains(&canonical));
    assert!(!result.to_string().contains(&password));
    assert_eq!(import(request).await.1, result);
    good["credentials"]["login_totp_secret"] = canonical.clone().into();
    good["name"] = "same credentials".into();
    let (_, duplicate) = import(pack(vec![good])).await;
    assert_eq!(duplicate["data"]["account_failed"], 1);
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(ids.len(), 1);
    let (_, read) = api(
        &app,
        "GET",
        &format!("{LIST}/{}/login-credentials", ids[0]),
        None,
        jwt,
    )
    .await;
    assert_eq!(read["data"]["login_totp_secret"], canonical);
    assert_eq!(read["data"]["login_password"], password);
}

#[tokio::test]
async fn account_bundle_validates_response_header_per_row() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut rows = Vec::new();
    for (name, value) in [
        ("valid", json!("  X-Trace-ID  ")),
        ("empty", json!(" ")),
        ("null", Value::Null),
        ("number", json!(17)),
        ("long", json!("a".repeat(65))),
        ("separator", json!("x:bad")),
    ] {
        let mut row = account(name);
        row["extra"] = json!({"upstream_request_id_header":value});
        rows.push(row);
    }
    let (code, result) = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":[],"accounts":rows}})),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(result["data"]["account_created"], 3);
    assert_eq!(result["data"]["account_failed"], 3);
    let ids: Vec<(String, String)> =
        sqlx::query_as("SELECT name,id FROM upstream_accounts ORDER BY name")
            .fetch_all(&db)
            .await
            .unwrap();
    for (name, id) in ids {
        let (code, doc) = api(&app, "GET", &format!("{LIST}/{id}"), None, jwt).await;
        assert_eq!(code, 200);
        let field = doc["data"]["extra"].get("upstream_request_id_header");
        if name == "valid" {
            assert_eq!(field.and_then(Value::as_str), Some("X-Trace-ID"));
        } else {
            assert!(field.is_none());
        }
    }
}

#[tokio::test]
async fn bound_account_import_requires_a_restorable_proxy_configuration() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let source = uuid::Uuid::now_v7();
    let origin = uuid::Uuid::now_v7();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(source.to_string())
        .execute(&db)
        .await
        .unwrap();
    let existing = json!({"name":"original","host":"original.invalid","port":80,"protocol":"http","status":"active","proxy_key":"ref-one"});
    let backup = json!({"name":"reserve","host":"reserve.invalid","port":80,"protocol":"http"});
    let mut row = account("bound");
    row["proxy_key"] = "ref-one".into();
    let pack = |proxies: Value| {
        let data = json!({"accounts":[row],"proxies":proxies});
        json!({"migration_origin":{"source_id":source,"source_account_id":origin,
            "sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))},"data":data})
    };
    let mut missing = existing.clone();
    missing["fallback_mode"] = "proxy".into();
    missing["backup_proxy_name"] = "missing".into();
    let request = pack(json!([backup, missing]));
    let (status, error) = api(&app, "POST", DATA, Some(request), jwt).await;
    assert_eq!(
        (status, error["reason"].as_str()),
        (409, Some("MIGRATION_PROXY_CONFLICT"))
    );
    let counts = || {
        sqlx::query_as::<_,(i64,i64,i64,i64)>("SELECT (SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM account_import_origins),(SELECT count(*) FROM account_import_receipts)").fetch_one(&db)
    };
    assert_eq!(counts().await.unwrap(), (0, 0, 0, 0));

    let mut forward = existing.clone();
    forward["fallback_mode"] = "proxy".into();
    forward["backup_proxy_name"] = "reserve".into();
    let preview = pack(json!([forward, backup]));
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{DATA}/preflight"),
            Some(preview),
            jwt
        )
        .await
        .0,
        200
    );
    assert_eq!(counts().await.unwrap(), (0, 0, 0, 0));
    let duplicate = json!({"name":"reserve","host":"another.invalid","port":80,"protocol":"http"});
    let ambiguous = pack(json!([forward, backup, duplicate]));
    assert_eq!(api(&app, "POST", DATA, Some(ambiguous), jwt).await.0, 409);
    assert_eq!(counts().await.unwrap(), (0, 0, 0, 0));

    let seed = json!({"data":{"accounts":[],"proxies":[existing]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(seed), jwt)
            .await
            .0,
        200
    );
    let mut changed = existing.clone();
    changed["status"] = "inactive".into();
    let request = pack(json!([backup, changed]));
    assert_eq!(api(&app, "POST", DATA, Some(request), jwt).await.0, 409);
    assert_eq!(counts().await.unwrap(), (1, 0, 0, 0));
    let request = pack(json!([existing]));
    let saved = api(&app, "POST", DATA, Some(request.clone()), jwt).await;
    assert_eq!(saved.0, 200);
    assert_eq!(
        api(&app, "POST", DATA, Some(request.clone()), jwt).await.1,
        saved.1
    );
    assert_eq!(counts().await.unwrap(), (1, 1, 1, 1));

    sqlx::query(
        "UPDATE account_import_origins SET outcome=json_set(outcome,'$.errors',json('[{}]'))",
    )
    .execute(&db)
    .await
    .unwrap();
    for expire in [false, true] {
        if expire {
            sqlx::query("DELETE FROM account_import_receipts")
                .execute(&db)
                .await
                .unwrap();
        }
        let (status, error) = api(&app, "POST", DATA, Some(request.clone()), jwt).await;
        assert_eq!(
            (status, error["reason"].as_str()),
            (409, Some("MIGRATION_PROXY_CONFLICT"))
        );
    }
}

#[tokio::test]
async fn bound_account_import_reconciles_sources_after_receipt_expiry() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let source = uuid::Uuid::now_v7().to_string();
    let origin = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,1)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_profit_settings VALUES(?,'9999999999.9999999999',1000001,2000002)")
        .bind(&origin).execute(&db).await.unwrap();
    let pack = |row: Value| {
        let data = json!({"accounts":[row],"proxies":[]});
        json!({"migration_origin":{"source_id":source,"source_account_id":origin,
            "sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))},"data":data})
    };
    let send = |input| api(&app, "POST", DATA, Some(input), jwt);
    let mut old = account("twin");
    old["expires_at"] = json!(-1);
    old["concurrency"] = json!(0);
    old["extra"] = json!({"anti_degradation":false,"protection_scope":"disabled",
        "quota_daily_reset_mode":"fixed","quota_daily_reset_at":"2025-01-02T00:00:00Z","quota_daily_used":8});
    old["auto_pause_on_expired"] = Value::Null;
    let input = pack(old);
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,0)")
        .bind(&source)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(send(input.clone()).await.0, 409);
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,1577836800000000)")
        .bind(&origin)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE legacy_account_creation_manifest SET accounts=1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_deletions VALUES(?,1577836800000001)")
        .bind(&origin)
        .execute(&db)
        .await
        .unwrap();
    let (status, blocked) = send(input.clone()).await;
    assert_eq!(status, 409);
    assert_eq!(blocked["reason"], "MIGRATION_SOURCE_ACCOUNT_DELETED");
    let untouched: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM upstream_accounts),
        (SELECT count(*) FROM account_import_receipts)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(untouched, (0, 0));
    sqlx::query("DELETE FROM legacy_account_deletions WHERE account_id=?")
        .bind(&origin)
        .execute(&db)
        .await
        .unwrap();
    let mut wrong = input.clone();
    wrong["migration_origin"]["sha256"] = json!("0".repeat(64));
    assert_eq!(send(wrong).await.0, 400);
    let mut wrong = input.clone();
    wrong["migration_origin"]["source_id"] = json!(uuid::Uuid::now_v7().to_string());
    assert_eq!(send(wrong).await.0, 409);
    let mut invalid = pack(json!({"name":"invalid"}));
    invalid["data"]["proxies"] = json!([{"name":"origin rollback","protocol":"https",
        "host":"fixture.invalid","port":443}]);
    invalid["migration_origin"]["sha256"] =
        hex::encode(Sha256::digest(invalid["data"].to_string().as_bytes())).into();
    assert_eq!(send(invalid).await.0, 400);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_proxies")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("INSERT INTO legacy_account_kinds(account_id,platform,account_type) VALUES(?,'openai','oauth')")
        .bind(&origin).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_account_export_settings VALUES(?,0,-9,'0.4321',-1,0)")
        .bind(&origin)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_export_manifest VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    for (field, wrong) in [
        ("concurrency", json!(3)),
        ("priority", json!(50)),
        ("rate_multiplier", json!(1)),
        ("expires_at", Value::Null),
        ("auto_pause_on_expired", json!(true)),
    ] {
        let mut stale = input["data"]["accounts"][0].clone();
        stale[field] = wrong;
        let (status, error) = send(pack(stale)).await;
        assert_eq!(
            (status, error["reason"].as_str()),
            (409, Some("MIGRATION_ACCOUNT_SETTINGS_CONFLICT"))
        );
    }
    let untouched: (i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM account_import_receipts)")
        .fetch_one(&db).await.unwrap();
    assert_eq!(untouched, (0, 0));
    let (code, reply) = send(input.clone()).await;
    assert_eq!(code, 200, "{reply}");
    let binding = &reply["data"]["migration_binding"];
    assert_eq!(binding["source_account_id"], origin);
    let target = binding["account_id"].as_str().unwrap();
    assert_ne!(target, origin);
    let exported = api(&app, "GET", DATA, None, jwt).await;
    assert_eq!(exported.0, 200);
    let saved = &exported.1["data"]["accounts"][0];
    assert_eq!(saved["priority"], -9);
    assert_eq!(saved["concurrency"], 0);
    assert_eq!(saved["extra"], input["data"]["accounts"][0]["extra"]);
    assert_eq!(saved["rate_multiplier"], json!(0.4321));
    assert_eq!(saved["expires_at"], -1);
    assert_eq!(saved["auto_pause_on_expired"], false);
    sqlx::query("UPDATE upstream_account_data SET rate_units=0,expires_at=NULL WHERE account_id=?")
        .bind(target)
        .execute(&db)
        .await
        .unwrap();
    let audit = api(
        &app,
        "POST",
        "admin/accounts/data/preflight",
        Some(input.clone()),
        jwt,
    )
    .await;
    assert_eq!(audit.0, 200);
    assert_eq!(
        audit.1["data"]["export_setting_differences"],
        json!(["rate_multiplier", "expires_at"])
    );
    assert_eq!(send(input.clone()).await.1, reply);
    let edited: (i64, Option<i64>) = sqlx::query_as(
        "SELECT rate_units,expires_at FROM upstream_account_data WHERE account_id=?",
    )
    .bind(target)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(edited, (0, None));
    let (units, created, updated): (String, String, String) = sqlx::query_as(
        "SELECT cost_e10,created_at,updated_at FROM account_profit_settings WHERE account_id=?",
    )
    .bind(target)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(units, "99999999999999999999");
    assert_eq!(created, "1970-01-01T00:00:01.000001Z");
    assert_eq!(updated, "1970-01-01T00:00:02.000002Z");
    // A restore can be structurally valid while its serialized receipt identifies the wrong row.
    // Reject mismatches in either receipt, including when both JSON documents agree with one another.
    for (tables, change_data) in [
        (&["account_import_receipts"][..], false),
        (
            &["account_import_origins", "account_import_receipts"][..],
            false,
        ),
        (
            &["account_import_origins", "account_import_receipts"][..],
            true,
        ),
    ] {
        if change_data {
            sqlx::query("UPDATE upstream_account_data SET row_index=7 WHERE account_id=?")
                .bind(target)
                .execute(&db)
                .await
                .unwrap();
        }
        for table in tables {
            sqlx::query(&format!(
                "UPDATE {table} SET outcome=json_set(outcome,'$.migration_binding.row_index',7)"
            ))
            .execute(&db)
            .await
            .unwrap();
        }
        for path in [DATA, "admin/accounts/data/preflight"] {
            let (status, body) = api(&app, "POST", path, Some(input.clone()), jwt).await;
            assert_eq!(status, 503);
            assert_eq!(body["reason"], "MIGRATION_BINDING_INCONSISTENT");
        }
        for table in tables {
            sqlx::query(&format!("UPDATE {table} SET outcome=?"))
                .bind(reply["data"].to_string())
                .execute(&db)
                .await
                .unwrap();
        }
        if change_data {
            sqlx::query("UPDATE upstream_account_data SET row_index=0 WHERE account_id=?")
                .bind(target)
                .execute(&db)
                .await
                .unwrap();
        }
    }
    let settings_path = format!("{LIST}/{target}/profit-settings");
    assert_eq!(
        api(
            &app,
            "PUT",
            &settings_path,
            Some(json!({"subscription_cost_points":null})),
            jwt
        )
        .await
        .0,
        200
    );
    sqlx::query("DELETE FROM account_import_receipts")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(keyed(&app, jwt.unwrap(), "retry", &input).await.1, reply);
    let mut reexport = input.clone();
    reexport["data"]["exported_at"] = json!("2026-11-25T10:00:00Z");
    assert_eq!(send(reexport.clone()).await.0, 400);
    reexport["migration_origin"]["sha256"] =
        hex::encode(Sha256::digest(reexport["data"].to_string().as_bytes())).into();
    assert_eq!(keyed(&app, jwt.unwrap(), "retry", &reexport).await.1, reply);
    assert_eq!(send(reexport).await.1, reply);
    let unrelated = json!({"data":{"proxies":[],"accounts":[account("another")]}});
    assert_eq!(keyed(&app, jwt.unwrap(), "retry", &unrelated).await.0, 409);
    assert_eq!(send(input.clone()).await.1, reply);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account_profit_settings")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(send(pack(account("twin"))).await.0, 409);
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(ids, [target]);
    assert_eq!(
        api(&app, "DELETE", &format!("{LIST}/{target}"), None, jwt)
            .await
            .0,
        200
    );
    for expire in [false, true] {
        if expire {
            sqlx::query("DELETE FROM account_import_receipts")
                .execute(&db)
                .await
                .unwrap();
        }
        let (status, outcome) = send(input.clone()).await;
        assert_eq!(status, 409);
        assert_eq!(outcome["reason"], "MIGRATION_TARGET_DELETED");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_accounts WHERE deleted_at IS NULL AND id=?"
        )
        .bind(target)
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM account_import_origins WHERE account_id=?"
        )
        .bind(target)
        .fetch_one(&db)
        .await
        .unwrap(),
        1
    );
}

#[tokio::test]
async fn account_profit_list_sorts_exact_amounts_and_raw_quota_before_paging() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let path = "admin/accounts/profit";
    assert_eq!(
        api(&app, "GET", path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let mut a = account("A");
    a["extra"] =
        json!({"passive_weekly_quota":{"used_percent":98,"reset_at":2},"codex_7d_used_percent":12});
    let mut b = account("B");
    b["extra"] = json!({"passive_weekly_quota":{"used_percent":65,"reset_at":4102444800i64}});
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[a,b],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        2
    );
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO account_profit_daily_rollups(account_id,bucket_date,account_name_snapshot,requests,tokens,revenue_e10,cost_e10,profit_e10)
        SELECT id,date('now','+8 hours'),name,1,4,CASE name WHEN 'A' THEN '9999999990000000002' ELSE '9999999990000000001' END,'0','0' FROM upstream_accounts;").execute(&db).await.unwrap();
    for (query, expected) in [
        ("sort_by=quota_7d_utilization", "A"),
        ("sort_by=period_7d_revenue&sort_order=asc", "B"),
        ("sort_by=period_7d_revenue&sort_order=asc&page=2", "A"),
    ] {
        let (code, reply) = api(
            &app,
            "GET",
            &format!("{path}?page_size=1&{query}"),
            None,
            jwt,
        )
        .await;
        assert_eq!(code, 200, "{reply}");
        let data = &reply["data"];
        assert_eq!(data["pages"], 2);
        assert_eq!(data["total"], 2);
        assert_eq!(data["items"][0]["name"], expected);
        if expected == "A" {
            assert_eq!(
                data["items"][0]["quota_7d"]["used_percent"].as_f64(),
                Some(12.0)
            );
        }
    }
    assert_eq!(
        api(&app, "GET", &format!("{path}?page_size=101"), None, jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "GET", &format!("{path}?sort_by=invalid"), None, jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "GET", &format!("{path}?platform=gemini"), None, jwt)
            .await
            .1["data"]["items"],
        json!([])
    );
}

#[tokio::test]
async fn migrated_profit_uses_daily_history_and_replaces_overlapping_days() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let pack = json!({"data":{"proxies":[],"accounts":[account("migrated")]}});
    assert_eq!(api(&app, "POST", DATA, Some(pack), jwt).await.0, 200);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO legacy_account_creation_times VALUES('source-account',1577836800123456);
        INSERT INTO legacy_account_creation_manifest VALUES(1,'old',1);
        INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'old',1,1,1,'0','0','0');
        INSERT INTO legacy_admin_usage_manifest VALUES(1,'old',1);
        INSERT INTO legacy_account_profit_manifest VALUES(1,'old',3,0);
        INSERT INTO account_import_origins SELECT 'old','source-account',id,zeroblob(32),'{}' FROM upstream_accounts;
        INSERT INTO legacy_account_profit_days VALUES
          ('source-account','2021-01-01','old name',2,10,'1.1111111111','2','-0.8888888889',1,1,1),
          ('source-account','2021-01-02','old name',9,90,'99','99','0',1,1,1),
          ('unrelated','2021-01-01','old name',10,10,'10','0','10',1,1,1);
        INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc)
          VALUES('record','a',1609588800000000,'m',1,0,0,'{"account_id":"source-account","total_cost":4,"actual_cost":3,"input_tokens":1,"output_tokens":2,"cache_creation_tokens":0,"cache_read_tokens":0}','{"account_stats_cost":4,"account_rate_multiplier":1}');
    "#).execute(&db).await.unwrap();
    let path = format!("{LIST}/{id}/profit?from=2021-01-01&to=2021-01-02");
    let expected = json!({"revenue_points":4.1111111111,"cost_usd":6,"profit_points":-1.8888888889,"requests":3,"tokens":13});
    for _ in 0..2 {
        let (code, detail) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(code, 200, "{detail}");
        assert_eq!(detail["data"]["lifetime"], expected);
        assert_eq!(detail["data"]["history"][0]["requests"], 1);
        assert_eq!(detail["data"]["history"][1]["requests"], 2);
        let (_, list) = api(&app, "GET", "admin/accounts/profit", None, jwt).await;
        assert_eq!(list["data"]["items"][0]["lifetime"], expected);
        assert_eq!(
            list["data"]["items"][0]["created_at"],
            "2020-01-01T00:00:00.123456Z"
        );
    }
    sqlx::query("UPDATE legacy_account_profit_manifest SET source_id='other'")
        .execute(&db)
        .await
        .unwrap();
    assert_ne!(api(&app, "GET", &path, None, jwt).await.0, 200);
}

#[tokio::test]
async fn account_profit_detail_retains_days_and_applies_cycle_cost_only_to_30_days() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let bundle = json!({"data":{"accounts":[account("profit detail")],"proxies":[]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(bundle), jwt).await.1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}/profit");
    assert_eq!(
        api(&app, "GET", &path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    sqlx::query("UPDATE upstream_account_data SET created_at='2024-01-01T00:00:00Z'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
        VALUES('k','a','k','{}','then','then','then')",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost)
        VALUES('profit','a','k',?,randomblob(32),zeroblob(32),1,'m',100000000,5000,1,0,'UTC','0',1,'settled',unixepoch()*1000000,4,2,'8.00000000','3.00000000')").bind(&id).execute(&db).await.unwrap();
    let (code, reply) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(code, 200, "{reply}");
    let period =
        json!({"requests":1,"tokens":6,"revenue_points":3,"cost_usd":4,"profit_points":-1});
    for key in [
        "today",
        "week",
        "month",
        "period_7d",
        "period_30d",
        "lifetime",
    ] {
        assert_eq!(reply["data"][key], period);
    }
    assert_eq!(reply["data"]["history"][0]["tokens"], 6);
    sqlx::query("DELETE FROM message_calls WHERE id='profit'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            &format!("{LIST}/{id}/profit-settings"),
            Some(json!({"subscription_cost_points":2.5})),
            jwt
        )
        .await
        .0,
        200
    );
    let (_, reply) = api(
        &app,
        "GET",
        &format!("{path}?from=2024-01-02&to=2024-01-04&page_size=2&page=2"),
        None,
        jwt,
    )
    .await;
    let data = &reply["data"];
    assert_eq!(data["lifetime"], period);
    assert_eq!(data["period_30d"]["profit_points"], 0.5);
    assert_eq!(data["total"], 3);
    assert_eq!(data["history"][0]["label"], "2024-01-02");
    assert_eq!(data["history"][0]["requests"], 0);
    assert_eq!(data["has_more"], false);
    assert_eq!(
        api(&app, "GET", &format!("{path}?page_size=101"), None, jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "DELETE", &format!("{LIST}/{id}"), None, jwt)
            .await
            .0,
        200
    );
    assert_eq!(
        api(&app, "GET", &format!("{path}?page=bad"), None, jwt)
            .await
            .0,
        404
    );
}

fn account(name: &str) -> Value {
    json!({"name":name,"type":"oauth","platform":"openai","credentials":{"access_token":uuid::Uuid::now_v7().to_string()}})
}

#[tokio::test]
async fn profit_settings_save_round_clear_and_protect_archived_accounts() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let bundle = json!({"data":{"accounts":[account("profit")],"proxies":[]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(bundle), jwt).await.1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}/profit-settings");
    let put = |v| api(&app, "PUT", &path, Some(v), jwt);
    let cost = |n: Value| json!({"subscription_cost_points":n});
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(cost(json!(2))),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for (input, expected) in [
        ("25.5", "25.5"),
        ("1.23456789015", "1.2345678902"),
        ("0", "0"),
    ] {
        let (code, reply) = put(cost(serde_json::from_str(input).unwrap())).await;
        assert_eq!(code, 200);
        assert_eq!(
            reply["data"]["subscription_cost_points"].to_string(),
            expected
        );
        assert!(
            chrono::DateTime::parse_from_rfc3339(reply["data"]["updated_at"].as_str().unwrap())
                .is_ok()
        );
    }
    for (value, status) in [
        (json!(-1), 400),
        (json!("2"), 400),
        (json!(10000000000i64), 500),
    ] {
        assert_eq!(put(cost(value)).await.0, status);
    }
    let saved = || sqlx::query_scalar::<_, String>("SELECT cost_e10 FROM account_profit_settings");
    assert_eq!(put(json!(1.25)).await.0, 400);
    assert_eq!(saved().fetch_one(&db).await.unwrap(), "0");
    for clear in [
        json!({"subscription_cost_points":null}),
        json!({}),
        Value::Null,
    ] {
        assert_eq!(put(cost(json!(8))).await.0, 200);
        assert_eq!(put(clear).await.1["data"], json!({}));
        assert!(saved().fetch_optional(&db).await.unwrap().is_none());
    }
    assert_eq!(put(cost(json!(25.5))).await.0, 200);
    assert_eq!(
        api(&app, "DELETE", &format!("{LIST}/{id}"), None, jwt)
            .await
            .0,
        200
    );
    let (code, reply) = put(cost(json!("invalid"))).await;
    assert_eq!(code, 404);
    assert_eq!(reply["message"], "Account not found");
    assert_eq!(saved().fetch_one(&db).await.unwrap(), "255000000000");
}

#[tokio::test]
async fn model_sync_preview_requires_admin_and_valid_destination() {
    let (_dir, app, _) = fixture().await;
    let path = "admin/accounts/models/sync-upstream-preview";
    let secret = uuid::Uuid::now_v7().to_string();
    let body = json!({"platform":"openai","type":"apikey","api_key":secret,"base_url":"ftp://example.test"});
    for (user, status) in [("b", 403), ("a", 400)] {
        let token = login(&app, user).await;
        let (code, response) = api(
            &app,
            "POST",
            path,
            Some(body.clone()),
            token["access_token"].as_str(),
        )
        .await;
        assert_eq!(code, status);
        assert!(!response.to_string().contains(&secret));
        if status == 400 {
            assert_eq!(response["message"], "Invalid OpenAI base URL");
        }
    }
}

#[tokio::test]
async fn subscription_tier_picker_counts_imported_accounts_and_filters_before_paging() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let path = "admin/accounts/subscription-tiers";
    assert_eq!(
        api(&app, "GET", path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let rows = [
        json!({"name":"first","platform":"openai","type":"oauth","credentials":{"plan_type":" Team / Plus "}}),
        json!({"name":"fourth","platform":"openai","type":"oauth","credentials":{"plan_type":"team-plus"}}),
        json!({"name":"second","platform":"gemini","type":"oauth","credentials":{"tier_id":"team-plus","plan_type":"ignored"}}),
        json!({"name":"third","platform":"openai","type":"apikey","credentials":{"base_url":"https://example.test"}}),
    ];
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":rows,"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        4
    );
    // Older bindings may have a NULL index until the next backfill.
    sqlx::query("UPDATE upstream_account_data SET subscription_tier=NULL WHERE account_id IN (SELECT id FROM upstream_accounts WHERE name='third')")
        .execute(&db).await.unwrap();
    let list = |path| api(&app, "GET", path, None, jwt);
    assert_eq!(
        list(path).await.1["data"],
        json!([
            {"value":"__unrecognized__","label":"Unrecognized","account_count":1},
            {"value":"team_plus","label":"Team Plus","account_count":2}
        ])
    );
    assert_eq!(
        list("admin/accounts/subscription-tiers?platform=%20GEMINI%20")
            .await
            .1["data"],
        json!([])
    );
    assert_eq!(
        list("admin/accounts/subscription-tiers?platform=%20OPENAI%20")
            .await
            .1["data"],
        json!([
            {"value":"__unrecognized__","label":"Unrecognized","account_count":1,"platform":"openai"},
            {"value":"team_plus","label":"Team Plus","account_count":2,"platform":"openai"}
        ])
    );
    let result = list("admin/accounts?subscription_tier=TEAM%2FPLUS&page_size=1&page=2")
        .await
        .1;
    assert_eq!(result["data"]["total"], 2);
    assert_eq!(result["data"]["items"][0]["subscription_tier"], "team_plus");
    assert_eq!(
        list("admin/accounts?subscription_tier=__unrecognized__")
            .await
            .1["data"]["items"][0]["name"],
        "third"
    );
}

#[tokio::test]
async fn v88_account_tiers_backfill_once_for_parent_and_shadow() {
    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let parent = json!({"name":"tier parent","platform":"openai","type":"oauth","credentials":{"plan_type":"Team / Plus"}});
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"accounts":[parent],"proxies":[]}})),
            jwt
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let result = api(
        &app,
        "POST",
        &format!("{LIST}/{id}/shadow"),
        Some(json!({})),
        jwt,
    )
    .await;
    assert_eq!(result.1["data"]["subscription_tier"], "team_plus");
    drop(app);
    sqlx::raw_sql("DROP INDEX upstream_data_by_tier; ALTER TABLE upstream_account_data DROP COLUMN subscription_tier;
        DELETE FROM _sqlx_migrations WHERE version=89;").execute(&db).await.unwrap();
    let path = dir.path().join("app.sqlite");
    drop(easyapi::Store::open(&path).await.unwrap());
    let tiers: Vec<String> =
        sqlx::query_scalar("SELECT subscription_tier FROM upstream_account_data")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(tiers, ["team_plus", "team_plus"]);
    sqlx::query(
        "UPDATE upstream_account_data SET subscription_tier='historical' WHERE account_id=?",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    drop(easyapi::Store::open(&path).await.unwrap());
    let tiers: Vec<String> = sqlx::query_scalar(
        "SELECT subscription_tier FROM upstream_account_data ORDER BY subscription_tier",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(tiers, ["historical", "team_plus"]);
}

#[tokio::test]
async fn imported_openai_catalog_uses_matching_go_snapshot() {
    use sha2::{Digest, Sha256};
    let (_dir, app, _) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    // The preimage uses encoding/json's struct field order, float64 and HTML escaping.
    let preimage = r#"{"Platform":"openai","Type":"apikey","Credentials":{"base_url":"https://example.test/?a\u0026b","number":1e-7}}"#;
    let snapshot = json!({"config_hash":hex::encode(Sha256::digest(preimage)),
        "synced_at":"2026-01-03T01:02:03Z","catalog":{"models":["live-b"," live-a ","live-a","*","gpt-5.4"]}});
    let make_row = |name: &str, cached: Value| {
        json!({"name":name,"type":"apikey","platform":"openai",
        "credentials":{"base_url":"https://example.test/?a&b","number":0.0000001,"model_mapping":{"alias":"target"}},
        "extra":{"upstream_model_catalog":cached}})
    };
    let mut stale = snapshot.clone();
    stale["config_hash"] = json!("stale");
    let mut configured = snapshot.clone();
    configured["configured"] = true.into();
    configured["mapping"] = json!(["target"]);
    let rows = [
        make_row("live", snapshot),
        make_row("stale", stale),
        make_row("configured", configured),
    ];
    let imported = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"accounts":rows,"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(imported.1["data"]["account_created"], 3);
    let list = api(&app, "GET", LIST, None, jwt).await.1;
    for row in list["data"]["items"].as_array().unwrap() {
        let path = format!("{LIST}/{}/models", row["id"].as_str().unwrap());
        let catalog = api(&app, "GET", &path, None, jwt).await.1;
        if row["name"] == "stale" {
            assert_eq!(catalog["data"][0]["id"], "alias");
            continue;
        }
        let models = catalog["data"].as_array().unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(
            models[0],
            json!({"id":"live-a","display_name":"live-a","created":0,"type":"model","object":"model","owned_by":"openai"})
        );
        assert_eq!(models[1]["id"], "live-b");
        let direct = api(&app, "GET", &format!("{path}?direct=true"), None, jwt)
            .await
            .1;
        assert_eq!(direct, catalog);
    }
}

#[tokio::test]
async fn account_model_picker_respects_mapping_and_direct_mode() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let row = json!({"name":"catalog","platform":"openai","type":"apikey","credentials":{
        "api_key":uuid::Uuid::now_v7(),"model_mapping":{"public-name":"private-target","removed":"gpt-5.4"}}});
    let res = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"accounts":[row],"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(res.1["data"]["account_created"], 1);
    let list = api(&app, "GET", LIST, None, jwt).await.1;
    let id = list["data"]["items"][0]["id"].as_str().unwrap();
    let path = format!("{LIST}/{id}/models");
    let member = login(&app, "b").await;
    assert_eq!(
        api(&app, "GET", &path, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (code, reply) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(
        reply["data"],
        json!([{"id":"public-name","display_name":"public-name","type":"model","created":0,"object":"model","owned_by":""}])
    );
    let direct = api(&app, "GET", &format!("{path}?direct=true"), None, jwt)
        .await
        .1;
    let catalog: Value =
        serde_json::from_str(include_str!("../../src/accounts/default-models.json")).unwrap();
    assert_eq!(direct["data"], catalog["openai"]);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.1, reply);

    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'model catalog fixture','openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)")
        .bind(id)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let issue = async |permission: &str| {
        issue_admin_key(
            &app,
            jwt,
            json!({"rules":[{"permissions":[permission],
            "group_ids":[group],"platforms":["openai"],"account_types":["apikey"]}]}),
        )
        .await
    };
    let reader = issue("accounts.read").await;
    let identity = issue("accounts.identity.read").await;
    let get = async |key: &str, suffix: &str| {
        let req = Request::get(format!("/api/v1/{path}{suffix}"))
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
    assert_eq!(get(&reader, "").await, (200, reply));
    assert_eq!(get(&reader, "?direct=true").await, (200, direct));
    assert_eq!(get(&identity, "").await.0, 403);
    sqlx::query("DELETE FROM upstream_account_groups WHERE account_id=? AND group_id=?")
        .bind(id)
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let (code, hidden) = get(&reader, "?direct=true").await;
    assert_eq!(code, 404);
    assert_eq!(hidden["message"], "账户不存在");
}

#[tokio::test]
async fn create_spark_shadow_inherits_parent_and_serializes_competing_requests() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let secret = uuid::Uuid::now_v7().to_string();
    let parent = json!({"name":"parent","platform":"openai","type":"oauth","concurrency":7,"priority":19,
        "credentials":{"access_token":secret},"extra":{"openai_long_context_billing_enabled":true}});
    let created = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":[],"accounts":[parent]}})),
        jwt,
    )
    .await;
    assert_eq!(created.1["data"]["account_created"], 1);
    let list = api(&app, "GET", LIST, None, jwt).await.1;
    let id = list["data"]["items"][0]["id"].as_str().unwrap();
    let route = format!("{LIST}/{id}/shadow");
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "POST",
            &route,
            Some(json!({})),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &route,
            Some(json!({"group_ids":[uuid::Uuid::now_v7()]})),
            jwt
        )
        .await
        .0,
        404
    );
    let create = || api(&app, "POST", &route, Some(json!({})), jwt);
    let (a, b) = tokio::join!(create(), create());
    let (ok, conflict) = if a.0 == 200 { (a, b) } else { (b, a) };
    assert_eq!(ok.0, 200);
    assert_eq!(conflict.0, 409);
    assert_eq!(conflict.1["reason"], "SPARK_SHADOW_ALREADY_EXISTS");
    let row = &ok.1["data"];
    assert_eq!(row["parent_account_id"], id);
    assert_eq!(row["name"], "parent (Spark)");
    assert_eq!(row["concurrency"], 7);
    assert_eq!(row["priority"], 19);
    assert_eq!(row["quota_dimension"], "spark");
    assert_eq!(row["extra"]["openai_long_context_billing_enabled"], true);
    assert_eq!(
        row["credentials"],
        json!({"model_mapping":{"gpt-5.3-codex-spark":"gpt-5.3-codex-spark"}})
    );
    assert!(!row.to_string().contains(&secret));
    let child = row["id"].as_str().unwrap();
    let shadow_reset = format!("admin/openai/accounts/{child}/reset-quota");
    let (status, body) = api(&app, "POST", &shadow_reset, None, jwt).await;
    assert_eq!(status, 409);
    assert_eq!(body["reason"], "SPARK_SHADOW_RESET_NOT_SUPPORTED");
    assert_eq!(
        api(
            &app,
            "POST",
            &shadow_reset,
            None,
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for (method, suffix) in [("GET", "quota"), ("POST", "reset-quota")] {
        let path = format!("admin/openai/accounts/{id}/{suffix}");
        let (status, body) = api(&app, method, &path, None, jwt).await;
        assert_eq!(status, 400);
        assert_eq!(body["reason"], "OPENAI_QUOTA_MISSING_ACCOUNT_ID");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM openai_quota_redemptions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let path = format!("{LIST}/{child}");
    let mappings = json!({"model_mapping":{"public":"upstream"},"compact_model_mapping":{"public":"compact"},
        "model_reasoning_efforts":{"public":"medium"}});
    let put = |body| api(&app, "PUT", &path, Some(body), jwt);
    let (code, updated) = put(json!({"type":"oauth","credentials":mappings})).await;
    assert_eq!(code, 200);
    assert_eq!(updated["data"]["credentials"], mappings);
    let (code, rejected) =
        put(json!({"credentials":{"access_token":"synthetic"},"name":"discard"})).await;
    assert_eq!(code, 400);
    assert_eq!(rejected["reason"], "SPARK_SHADOW_NO_CREDENTIALS");
    let (code, rejected) = put(json!({"type":"apikey"})).await;
    assert_eq!(code, 400);
    assert_eq!(rejected["reason"], "SPARK_SHADOW_IMMUTABLE_TYPE");
    let (_, saved) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(saved["data"]["name"], "parent (Spark)");
    assert_eq!(saved["data"]["credentials"], mappings);
    let (code, cleared) = put(json!({"credentials":{}})).await;
    assert_eq!(code, 200);
    assert_eq!(cleared["data"]["credentials"], json!({}));
    let nested = api(
        &app,
        "POST",
        &format!("{LIST}/{child}/shadow"),
        Some(json!({})),
        jwt,
    )
    .await;
    assert_eq!(nested.0, 400);
    assert_eq!(nested.1["reason"], "SPARK_SHADOW_PARENT_IS_SHADOW");
}

#[tokio::test]
async fn spark_shadow_reads_only_live_parent_display_fields() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let secret = uuid::Uuid::now_v7().to_string();
    let expires = "2030-04-15T12:00:00Z";
    let parent = json!({"name":"parent","platform":"openai","type":"oauth","credentials":{
        "access_token":secret,"email":"parent@example.test","plan_type":"plus","subscription_expires_at":expires,"chatgpt_account_id":1234},
        "extra":{"privacy_mode":"training_off","private_extension":secret}});
    let child = json!({"name":"child","platform":"openai","type":"oauth","credentials":{"access_token":uuid::Uuid::now_v7()}});
    let created = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":[],"accounts":[parent,child]}})),
        jwt,
    )
    .await;
    assert_eq!(created.1["data"]["account_created"], 2);
    let parent: String = sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='parent'")
        .fetch_one(&db)
        .await
        .unwrap();
    let child: String = sqlx::query_scalar("UPDATE upstream_accounts SET parent_account_id=?,quota_dimension='spark' WHERE name='child' RETURNING id").bind(&parent).fetch_one(&db).await.unwrap();
    let detail = format!("{LIST}/{child}");
    let (code, data) = api(&app, "GET", &format!("{LIST}/{parent}"), None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(
        data["data"]["credentials"]["subscription_expires_at"],
        expires
    );
    assert!(data["data"].get("parent_email").is_none());
    for path in [format!("{LIST}?search=child"), detail.clone()] {
        let (code, data) = api(&app, "GET", &path, None, jwt).await;
        assert_eq!(code, 200);
        assert!(!data.to_string().contains(&secret));
        let row = if path == detail {
            &data["data"]
        } else {
            &data["data"]["items"][0]
        };
        assert_eq!(row["parent_email"], "parent@example.test");
        assert_eq!(row["parent_plan_type"], "plus");
        assert_eq!(row["parent_privacy_mode"], "training_off");
        assert_eq!(row["parent_subscription_expires_at"], expires);
        assert_eq!(row["parent_chatgpt_account_id"], "1234");
        assert!(row["credentials"].get("subscription_expires_at").is_none());
    }
    sqlx::query("UPDATE upstream_accounts SET deleted_at=unixepoch() WHERE id=?")
        .bind(&parent)
        .execute(&db)
        .await
        .unwrap();
    let (code, data) = api(&app, "GET", &detail, None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(data["data"]["parent_account_id"], parent);
    assert!(data["data"].get("parent_email").is_none());
}

#[tokio::test]
async fn account_detail_for_group_references_checks_identity_state_and_redaction() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let jwt = a["access_token"].as_str();
    let secret = uuid::Uuid::now_v7().to_string();
    let row = json!({"name":"display me","platform":"openai","type":"apikey","notes":"fixture note",
        "credentials":{"api_key":secret,"base_url":"https://relay.example.test/api/v1/","email":"ref@example.test","private_extension":{"secret":secret}},
        "extra":{"private_extension":secret},"rate_multiplier":1.2345});
    let res = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"accounts":[row],"proxies":[]}})),
        jwt,
    )
    .await;
    assert_eq!(res.1["data"]["account_created"], 1);
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    assert_eq!(api(&app, "GET", &path, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", &path, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let bad = api(&app, "GET", &format!("{LIST}/bad"), None, jwt).await;
    assert_eq!(
        bad,
        (400, json!({"code":400,"message":"Invalid account ID"}))
    );
    let missing = (
        404,
        json!({"code":404,"reason":"ACCOUNT_NOT_FOUND","message":"account not found"}),
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{LIST}/{}", uuid::Uuid::now_v7()),
            None,
            jwt
        )
        .await,
        missing
    );
    sqlx::query("UPDATE upstream_account_data SET status='disabled',schedulable=0,rate_limit_reset_at=1700000000").execute(&db).await.unwrap();
    let (code, body) = api(
        &app,
        "GET",
        &format!("{LIST}/%20{}%20", id.replace('-', "")),
        None,
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    assert!(!body.to_string().contains(&secret));
    let info = &body["data"];
    for (key, expected) in [
        ("id", json!(id)),
        ("name", json!("display me")),
        ("status", json!("disabled")),
        ("schedulable", json!(false)),
        ("rate_multiplier", json!(1.2345)),
        ("notes", json!("fixture note")),
        (
            "credentials",
            json!({"email":"ref@example.test","base_url":"https://relay.example.test/api/v1/"}),
        ),
        ("credentials_status", json!({"has_api_key":true})),
        (
            "extra",
            json!({"openai_long_context_billing_enabled":false}),
        ),
        ("current_concurrency", json!(0)),
        ("rate_limit_reset_at", json!("2023-11-14T22:13:20Z")),
        ("overload_until", Value::Null),
    ] {
        assert_eq!(info.get(key), Some(&expected), "{key}");
    }
    // An incomplete projection isn't a missing account. A deleted identity is never returned.
    sqlx::query("DELETE FROM upstream_account_data")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 503);
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await, missing);
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 401);
}

async fn keyed(app: &Router, jwt: &str, key: &str, pack: &Value) -> (u16, Value) {
    keyed_at(app, DATA, jwt, key, pack).await
}

async fn keyed_at(app: &Router, path: &str, jwt: &str, key: &str, pack: &Value) -> (u16, Value) {
    let req = Request::post(format!("/api/v1/{path}"))
        .header("authorization", format!("Bearer {jwt}"))
        .header("content-type", "application/json")
        .header("idempotency-key", key)
        .body(Body::from(pack.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    (
        res.status().as_u16(),
        serde_json::from_slice(&to_bytes(res.into_body(), 32768).await.unwrap()).unwrap(),
    )
}

const IMPORT_PREVIEW: &str = "admin/accounts/data/preflight";

#[tokio::test]
async fn ordinary_backup_preview_matches_mixed_import_and_replays() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let member = login(&app, "b").await;
    let make_account = |platform: &str, proxy: &str| {
        json!({
            "NaMe": platform, "PLATFORM": platform, "Type":"apikey", "Proxy_KEY":proxy,
            "CrEdEnTiAlS":{"api_key":uuid::Uuid::now_v7().to_string(),"VendorTag":"A","vendortag":"B"},
            "ExTrA":{"Region":"A","region":"B"}, "FutureFlag":1,"futureflag":2
        })
    };
    let pack = json!({"skip_default_group_bind":true,"data":{
        "type":"sub2api-bundle","version":1,
        "proxies":[{"pRoXy_KeY":"primary","PROTOcol":"http","PORT":80,"hOsT":"fixture.invalid"}],
        "accounts":[make_account("openai","primary"),make_account("gemini","primary"),make_account("gemini","missing")]
    }});
    let counts = || {
        sqlx::query_as::<_,(i64,i64,i64,i64)>(
        "SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM upstream_proxies),
                (SELECT count(*) FROM account_import_origins),(SELECT count(*) FROM account_import_receipts)"
    ).fetch_one(&db)
    };
    assert_eq!(
        api(
            &app,
            "POST",
            IMPORT_PREVIEW,
            Some(pack.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let preview =
        async |key: &str, input: &Value| keyed_at(&app, IMPORT_PREVIEW, jwt, key, input).await;
    let mut mixed_case = pack.clone();
    let header = mixed_case["data"].as_object_mut().unwrap();
    for name in ["accounts", "proxies", "version", "type"] {
        let value = header.remove(name).unwrap();
        header.insert(name.to_ascii_uppercase(), value);
    }
    let (status, response) = preview("batch", &mixed_case).await;
    assert_eq!(status, 200, "{response}");
    let report = &response["data"];
    assert_eq!(report["preflight"], true);
    assert_eq!(report["would_replay"], false);
    let outcome = &report["result"];
    assert_eq!(outcome["proxy_created"], 1);
    assert_eq!(outcome["account_created"], 2);
    assert_eq!(outcome["account_failed"], 1);
    assert_eq!(outcome["errors"][0]["name"], "#3");
    assert_eq!(counts().await.unwrap(), (0, 0, 0, 0));

    let (status, applied) = keyed(&app, jwt, "batch", &pack).await;
    assert_eq!(status, 200);
    assert_eq!(&applied["data"], outcome);
    assert_eq!(
        preview("batch", &mixed_case).await.1["data"],
        json!({"preflight":true,"would_replay":true,"result":outcome})
    );
    let mut changed = pack.clone();
    changed["data"]["accounts"][0]["NaMe"] = "changed".into();
    assert_eq!(preview("batch", &changed).await.0, 409);
    let mut ambiguous = pack.clone();
    ambiguous["data"]["accounts"][0]["name"] = "second spelling".into();
    assert_eq!(preview("fresh", &ambiguous).await.0, 400);
    assert_eq!(keyed(&app, jwt, "fresh", &ambiguous).await.0, 400);
    let (status, export) = api(&app, "GET", DATA, None, Some(jwt)).await;
    assert_eq!(status, 200);
    let saved = export["data"]["accounts"].as_array().unwrap();
    assert_eq!(saved.len(), 2);
    for row in saved {
        assert_eq!(row["credentials"]["VendorTag"], "A");
        assert_eq!(row["credentials"]["vendortag"], "B");
        assert_eq!(row["extra"]["Region"], "A");
        assert_eq!(row["extra"]["region"], "B");
        assert!(row["proxy_key"].is_string());
    }
    let fresh = preview("new", &pack).await.1;
    assert_eq!(fresh["data"]["would_replay"], false);
    assert_eq!(fresh["data"]["result"]["account_failed"], 3);
    assert_eq!(counts().await.unwrap(), (2, 1, 0, 1));
}

#[tokio::test]
async fn old_import_receipts_with_ignored_proxy_fields_protect_retries() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    // Before the upgrade the proxy DTO hashed only lowercase fields.
    let old = json!({"data":{"proxies":[{"port":80}],"accounts":[]}});
    let mixed = json!({"data":{"proxies":[{"port":80,"HOST":"retry.invalid","Protocol":"http"}],"accounts":[]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(old.clone()), Some(jwt))
            .await
            .1["data"]["proxy_failed"],
        1
    );
    assert_eq!(keyed(&app, jwt, "old-key", &old).await.0, 200);
    for path in [IMPORT_PREVIEW, DATA] {
        assert_eq!(
            api(&app, "POST", path, Some(mixed.clone()), Some(jwt))
                .await
                .0,
            409
        );
        assert_eq!(keyed_at(&app, path, jwt, "old-key", &mixed).await.0, 409);
    }
    let counts: (i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM account_import_receipts)")
        .fetch_one(&db).await.unwrap();
    assert_eq!(counts, (0, 2));
    let (status, applied) = keyed(&app, jwt, "reviewed", &mixed).await;
    assert_eq!(status, 200);
    assert_eq!(applied["data"]["proxy_created"], 1);
    assert_eq!(keyed(&app, jwt, "reviewed", &mixed).await.1, applied);
}

#[tokio::test]
async fn ordinary_backup_preview_rolls_back_reclaimed_go_receipts() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let pack = json!({"data":{"AcCoUnTs":[{"NAME":"alias","TYPE":"apikey","PLATform":"gemini","CREDENTIALS":{"VendorTag":"sample"},"FutureFlag":1,"futureflag":2}],"PrOxIeS":[],"EXPORTED_AT":"fixture","SKIPPED_SHADOWS":2}});
    let fingerprint = hex::encode(Sha256::digest(concat!(
        "POST\n/api/v1/admin/accounts/data\nadmin:a\n",
        r#"{"data":{"exported_at":"fixture","proxies":[],"accounts":[{"name":"alias","platform":"gemini","type":"apikey","credentials":{"VendorTag":"sample"},"concurrency":0,"priority":0}],"skipped_shadows":2},"skip_default_group_bind":null}"#
    )));
    for (key, status, outcome) in [
        ("finished", "succeeded", Some("{}")),
        ("retry", "failed_retryable", None),
    ] {
        sqlx::query("INSERT INTO legacy_account_import_receipts(scope,key_hash,fingerprint,status,expires_us,outcome)
                     VALUES('admin.accounts.import_data',?,?,?,4102444800000000,?)")
            .bind(hex::encode(Sha256::digest(key))).bind(&fingerprint).bind(status).bind(outcome)
            .execute(&db).await.unwrap();
    }
    let preview = async |key: &str| keyed_at(&app, IMPORT_PREVIEW, jwt, key, &pack).await;
    assert_eq!(
        preview("finished").await.1["data"],
        json!({"preflight":true,"would_replay":true,"result":{}})
    );
    sqlx::query(
        "CREATE TRIGGER reject_reclaim BEFORE UPDATE ON legacy_account_import_receipts
                 BEGIN SELECT RAISE(ABORT,'fixture interruption'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(preview("retry").await.0, 503);
    sqlx::query("DROP TRIGGER reject_reclaim")
        .execute(&db)
        .await
        .unwrap();
    let (status, response) = preview("retry").await;
    assert_eq!(status, 200, "{response}");
    assert_eq!(response["data"]["would_replay"], false);
    let before: (i64, i64) = sqlx::query_as(
        "SELECT expires_us,(SELECT count(*) FROM account_import_receipts)
        FROM legacy_account_import_receipts WHERE status='failed_retryable' AND outcome IS NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(before, (4102444800000000, 0));
    let applied = keyed(&app, jwt, "retry", &pack).await;
    assert_eq!(applied.0, 200);
    assert_eq!(applied.1["data"], response["data"]["result"]);
    assert_eq!(preview("retry").await.1["data"]["would_replay"], true);
}

#[tokio::test]
async fn strict_account_import_requires_a_key_and_uses_the_configured_expiry() {
    // Store reads deployment settings at startup. Isolate this server's environment.
    const CHILD: &str = "EASYAPI_TEST_STRICT_ACCOUNT_IMPORT";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(CHILD, "1")
            .env("IDEMPOTENCY_OBSERVE_ONLY", "false")
            .env("IDEMPOTENCY_DEFAULT_TTL_SECONDS", "120")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let (dir, _, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    let app = easyapi::router(store);
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let pack = json!({"data":{"accounts":[account("strict")],"proxies":[]}});
    let (status, preview) = api(&app, "POST", IMPORT_PREVIEW, Some(pack.clone()), Some(jwt)).await;
    assert_eq!(status, 200);
    assert_eq!(preview["data"]["result"]["account_created"], 1);
    let (status, result) = api(&app, "POST", DATA, Some(pack.clone()), Some(jwt)).await;
    assert_eq!(status, 400);
    assert_eq!(result["reason"], "IDEMPOTENCY_KEY_REQUIRED");
    let form = json!({"name":"strict-create","platform":"openai","type":"apikey","credentials":{}});
    for (path, payload) in [
        ("admin/accounts", form.clone()),
        ("admin/accounts/batch", json!({"accounts":[form]})),
        (
            "admin/accounts/00000000-0000-7000-8000-000000000001/duplicate",
            Value::Null,
        ),
    ] {
        let (status, error) = api(&app, "POST", path, Some(payload), Some(jwt)).await;
        assert_eq!(status, 400);
        assert_eq!(error["reason"], "IDEMPOTENCY_KEY_REQUIRED");
    }
    let before: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&db)
        .await
        .unwrap();
    let result = keyed(&app, jwt, " batch ", &pack).await;
    assert_eq!(result.0, 200);
    assert_eq!(result, keyed(&app, jwt, "batch", &pack).await);
    let (count, expires, now, accounts): (i64,i64,i64,i64) = sqlx::query_as(
        "SELECT count(*),max(expires_at),unixepoch(),(SELECT count(*) FROM upstream_accounts) FROM account_import_receipts"
    ).fetch_one(&db).await.unwrap();
    assert_eq!((count, accounts), (1, 1));
    assert!((before + 120..=now + 120).contains(&expires));
}

#[tokio::test]
async fn concurrent_keyed_retry_conflict_and_explicit_duplicate_confirmation() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str().unwrap();
    let mut pack = json!({"data":{"accounts":[account("first")],"proxies":[]}});
    for key in ["two words", &"a".repeat(129)] {
        let (status, body) = keyed(&app, jwt, key, &pack).await;
        assert_eq!(status, 400);
        assert_eq!(body["reason"], "IDEMPOTENCY_KEY_INVALID");
    }
    let (one, two) = tokio::join!(
        keyed(&app, jwt, "batch", &pack),
        keyed(&app, jwt, "  batch  ", &pack)
    );
    assert_eq!(one.0, 200);
    assert_eq!(one.1["data"]["account_created"], 1);
    assert_eq!(one, two);
    pack["data"]["accounts"][0]["name"] = "second".into();
    assert_eq!(keyed(&app, jwt, "batch", &pack).await.0, 409);
    let dup = keyed(&app, jwt, "review", &pack).await;
    assert_eq!(dup.1["data"]["account_failed"], 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    pack["confirm_existing_credentials"] = true.into();
    assert_eq!(
        keyed(&app, jwt, "confirmed", &pack).await.1["data"]["account_created"],
        1
    );
}

#[tokio::test]
async fn headers_default_group_binding_and_cross_row_proxy_conflict() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'openai-default','openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    for (idx, kind) in ["", "sub2api-data", "easysub2api-data", "sub2api-bundle"]
        .iter()
        .enumerate()
    {
        let mut row = account(&format!("Fixture {idx}"));
        row["credentials"]["login_password"] = uuid::Uuid::now_v7().to_string().into();
        row["credentials"]["cookie"] = "scrub".into();
        if idx == 0 {
            row["platform"] = "anthropic".into();
        }
        let mut p =
            json!({"data":{"accounts":[row],"proxies":[]},"skip_default_group_bind":idx==1});
        if idx > 0 {
            p["data"]["type"] = (*kind).into();
            p["data"]["version"] = (idx % 2).into();
        }
        let got = api(&app, "POST", DATA, Some(p), jwt).await;
        assert_eq!(got.1["data"]["account_created"], 1);
    }
    let result = api(
        &app,
        "GET",
        &format!("admin/accounts?group={group}"),
        None,
        jwt,
    )
    .await
    .1;
    let item = &result["data"]["items"][0];
    assert_eq!(item["group_ids"], json!([group]));
    assert_eq!(item["concurrency"], 0);
    assert_eq!(item["rate_multiplier"], 1);
    assert_eq!(item["auto_pause_on_expired"], true);
    assert_eq!(
        item["credentials_status"],
        json!({"has_login_password":true,"has_access_token":true})
    );
    assert_eq!(result["data"]["total"], 2);
    let priorities: Vec<i64> =
        sqlx::query_scalar("SELECT priority FROM upstream_account_groups WHERE group_id=?")
            .bind(&group)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(priorities, [1, 1]);
    let group_events: Vec<String> = sqlx::query_scalar("SELECT payload FROM account_scheduler_events WHERE event_type='account_groups_changed' ORDER BY id")
        .fetch_all(&db).await.unwrap();
    let expected_group = json!({"group_ids":[group]}).to_string();
    assert_eq!(group_events, [expected_group.clone(), expected_group]);
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(json!({"data":{"version":2,"proxies":[],"accounts":[]}})),
            jwt
        )
        .await
        .0,
        400
    );
    let mut row = account("ambiguous");
    row["proxy_key"] = "shared-alias".into();
    let p = json!({"port":443,"host":"a.invalid","protocol":"https","proxy_key":"shared-alias"});
    let mut other = p.clone();
    other["host"] = "b.invalid".into();
    let got = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"accounts":[row],"proxies":[p,other]}})),
        jwt,
    )
    .await
    .1;
    for (k, n) in [
        ("proxy_created", 1),
        ("proxy_failed", 1),
        ("account_failed", 1),
        ("account_created", 0),
    ] {
        assert_eq!(got["data"][k], n);
    }
}

#[tokio::test]
async fn database_failure_rolls_back_the_entire_mixed_batch() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let p = json!({"data":{"accounts":[account("good"),account("fault")],"proxies":[{"port":443,"protocol":"https","host":"fixture.invalid"}]}});
    sqlx::query("CREATE TRIGGER import_fault BEFORE INSERT ON upstream_account_data WHEN NEW.row_index=1 BEGIN SELECT RAISE(ABORT,'injected failure'); END").execute(&db).await.unwrap();
    let (s, body) = api(&app, "POST", DATA, Some(p.clone()), jwt).await;
    assert_eq!(s, 503);
    assert!(!body.to_string().contains("injected"));
    let counts:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM upstream_proxy_refs),(SELECT count(*) FROM account_import_receipts)").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (0, 0, 0, 0));
    sqlx::query("DROP TRIGGER import_fault")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", DATA, Some(p), jwt).await.1["data"]["account_created"],
        2
    );
}

#[tokio::test]
async fn mixed_import_atomic_rows_redaction_and_retry() {
    let (dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let secret = uuid::Uuid::now_v7().to_string();
    let hidden = uuid::Uuid::now_v7().to_string();
    let alias = uuid::Uuid::now_v7().to_string();
    let mut row = json!({"name":"Shared name","type":"apikey","platform":"openai","credentials":{"api_key":secret,"vendor_blob":{"opaque":hidden}},"proxy_key":alias,"extra":{"vendor_blob":{"opaque":hidden}},"concurrency":2,"priority":7,"rate_multiplier":1.2345,"auto_pause_on_expired":false,"expires_at":1893456000});
    row["extra"]["anti_degrade"] =
        json!({"enabled":true,"mode":"imported","prev":{"concurrency":99}});
    row["extra"]["quota_daily_limit"] = json!(12);
    row["extra"]["quota_daily_reset_mode"] = json!("fixed");
    row["extra"]["quota_daily_start"] = json!("2000-01-01T00:00:00Z");
    row["extra"]["quota_daily_used"] = json!(11);
    let mut other = row.clone();
    other["credentials"]["api_key"] = uuid::Uuid::now_v7().to_string().into();
    let mut bad = row.clone();
    bad["proxy_key"] = "missing".into();
    let mut invalid_window = other.clone();
    invalid_window["extra"]["quota_reset_timezone"] = json!("Invalid/Zone");
    let mut pack = json!({"data":{"accounts":[row,other,bad,invalid_window],"proxies":[{"name":"Proxy fixture","host":"fixture.invalid","protocol":"https","port":443,"proxy_key":alias}],"exported_at":"first","type":"sub2api-bundle","version":1}});
    assert_eq!(
        api(&app, "POST", DATA, Some(pack.clone()), None).await.0,
        401
    );
    assert_eq!(
        api(
            &app,
            "POST",
            DATA,
            Some(pack.clone()),
            b["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(
        api(&app, "GET", LIST, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let first = api(&app, "POST", DATA, Some(pack.clone()), jwt).await;
    let imported_changes = || {
        sqlx::query_scalar::<_,String>("SELECT account_id FROM account_scheduler_events WHERE event_type='account_changed' ORDER BY id").fetch_all(&db)
    };
    let changed = imported_changes().await.unwrap();
    assert_eq!(changed.len(), 2);
    assert_ne!(changed[0], changed[1]);
    assert_eq!(first.0, 200);
    let report = &first.1["data"];
    assert_eq!(report["account_created"], 2);
    assert_eq!(report["proxy_created"], 1);
    assert_eq!(report["account_failed"], 2);
    assert_eq!(report["errors"][1]["name"], "#4");
    assert!(
        report["errors"][1]["message"]
            .as_str()
            .unwrap()
            .contains("quota_reset_timezone")
    );
    assert_eq!(report["errors"][0]["name"], "#3");
    pack["data"]["exported_at"] = "second".into();
    pack["skip_default_group_bind"] = true.into();
    let reopened = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    assert_eq!(
        api(&reopened, "POST", DATA, Some(pack.clone()), jwt).await,
        first
    );
    assert_eq!(imported_changes().await.unwrap(), changed);
    let (s, page) = api(
        &app,
        "GET",
        "admin/accounts?platform=openai&type=apikey&search=Shared&group=ungrouped&page_size=1",
        None,
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    let p = &page["data"];
    assert_eq!(p["total"], 2);
    assert_eq!(p["pages"], 2);
    let item = &p["items"][0];
    assert_eq!(item["protection_mode"], "generic");
    assert_eq!(item["concurrency"], 2);
    let exported = api(&app, "GET", DATA, None, jwt).await;
    assert_eq!(exported.0, 200);
    for saved in exported.1["data"]["accounts"].as_array().unwrap() {
        assert_eq!(saved["extra"]["anti_degrade"]["prev"]["concurrency"], 2);
        assert_eq!(saved["extra"]["quota_daily_used"], 0);
        assert!(saved["extra"]["quota_daily_reset_at"].is_string());
    }
    assert_eq!(item["credentials_status"]["has_api_key"], true);
    assert_eq!(item["proxy"]["name"], "Proxy fixture");
    assert_eq!(item["rate_multiplier"].to_string(), "1.2345");
    assert_eq!(item["auto_pause_on_expired"], false);
    for v in [&secret, &hidden, &alias] {
        assert!(!page.to_string().contains(v));
        assert!(!first.1.to_string().contains(v));
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_accounts WHERE proxy_id IS NOT NULL"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        2
    );
    for path in ["app.sqlite", "app.sqlite-wal"] {
        if let Ok(bytes) = std::fs::read(dir.path().join(path)) {
            for v in [&secret, &hidden, &alias] {
                assert!(!bytes.windows(v.len()).any(|w| w == v.as_bytes()));
            }
        }
    }
}

#[tokio::test]
async fn opencode_usage_settings_require_admin_and_keep_last_valid_configuration() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let original = json!({"enabled":false,"interval_minutes":60,"debounce_minutes":1}).to_string();
    sqlx::query("INSERT OR REPLACE INTO opencode_go_usage_settings(name,value) VALUES('opencode_go_usage_settings',?)").bind(&original).execute(&db).await.unwrap();
    let path = "admin/accounts/opencode-go-usage/settings";
    retired.check("GET", path, None).await;
    for minutes in [0, 30, 90, 1441] {
        retired
            .check(
                "PUT",
                path,
                Some(json!({"enabled":true,"interval_minutes":minutes})),
            )
            .await;
    }
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT value FROM opencode_go_usage_settings")
            .fetch_all(&db)
            .await
            .unwrap(),
        [original]
    );
}

#[tokio::test]
async fn opencode_group_switch_and_snapshot_follow_exact_key_across_platforms() {
    let (dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let shared = uuid::Uuid::now_v7().to_string();
    let other = uuid::Uuid::now_v7().to_string();
    let mut rows = Vec::new();
    for (name, platform, key, base, mode) in [
        ("source", "opencode_go", &shared, "", "go"),
        (
            "mounted",
            "openai",
            &shared,
            "HTTPS://OPENCODE.AI:443/Zen/Go/v1/",
            "",
        ),
        ("other", "openai", &other, "https://opencode.ai/zen/go", ""),
        ("zen", "opencode_go", &shared, "", "zen"),
        (
            "lookalike",
            "anthropic",
            &shared,
            "https://opencode.ai/zen/go?x",
            "",
        ),
    ] {
        let mut row = json!({"name":name,"platform":platform,"type":"apikey","credentials":{"api_key":key,"base_url":base}});
        if !mode.is_empty() {
            row["credentials"]["account_mode"] = json!(mode);
        }
        if name == "source" {
            row["extra"] = json!({"opencode_go_usage_snapshot":{"status":"ok","last_attempt_at":"2026-01-01T00:00:00Z","next_refresh_at":"2026-01-01T00:15:00Z","unknown_field":"discard"}});
        }
        rows.push(row);
    }
    let (_, imported) = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"proxies":[],"accounts":rows}})),
        token,
    )
    .await;
    assert_eq!(imported["data"]["account_created"], 5);
    let id = async |name: &str| {
        sqlx::query_scalar::<_, String>("SELECT id FROM upstream_accounts WHERE name=?")
            .bind(name)
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let source = id("source").await;
    let mounted = id("mounted").await;
    let path = |id: &str| format!("admin/accounts/{id}/opencode-go-usage");
    // A pre-0230 row must remain readable without reactivating a retired usage index.
    sqlx::query("UPDATE upstream_account_data SET opencode_usage_group=NULL WHERE account_id=?")
        .bind(&mounted)
        .execute(&db)
        .await
        .unwrap();
    let projection = "SELECT opencode_usage_group IS NULL,credential_tag,updated_at FROM upstream_account_data WHERE account_id=?";
    let before: (bool, Vec<u8>, String) = sqlx::query_as(projection)
        .bind(&mounted)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(before.0);
    for _ in 0..2 {
        drop(
            easyapi::Store::open(&dir.path().join("app.sqlite"))
                .await
                .unwrap(),
        );
        let after: (bool, Vec<u8>, String) = sqlx::query_as(projection)
            .bind(&mounted)
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(before == after);
    }
    for name in ["source", "mounted", "other", "zen", "lookalike"] {
        let account = id(name).await;
        let route = path(&account);
        retired.check("GET", &route, None).await;
        retired
            .check(
                "PUT",
                &format!("{route}/auto-refresh"),
                Some(json!({"enabled":true})),
            )
            .await;
        let expected = if matches!(name, "mounted" | "other") {
            200
        } else {
            404
        };
        let (status, detail) = api(&app, "GET", &format!("{LIST}/{account}"), None, token).await;
        assert_eq!(status, expected);
        assert!(detail["data"].get("opencode_go_usage").is_none());
        assert!(!detail.to_string().contains(&shared));
    }
    let after: (bool, Vec<u8>, String) = sqlx::query_as(projection)
        .bind(&mounted)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(before == after);
    let (code, restored) = api(&app, "GET", &format!("{DATA}?ids={mounted}"), None, token).await;
    assert_eq!(code, 200);
    let creds = &restored["data"]["accounts"][0]["credentials"];
    assert!(creds["api_key"] == shared);
    assert_eq!(creds["base_url"], "HTTPS://OPENCODE.AI:443/Zen/Go/v1/");
    let exported = api(&app, "GET", &format!("{DATA}?ids={source}"), None, token).await;
    assert_eq!(exported.0, 200);
    assert_eq!(
        exported.1["data"]["accounts"][0]["extra"]["opencode_go_usage_snapshot"]["status"],
        "ok"
    );
}

#[tokio::test]
async fn manual_opencode_refresh_checks_group_cooldown_and_eligibility_before_network() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let key = uuid::Uuid::now_v7().to_string();
    let data = json!({"data":{"proxies":[],"accounts":[
        {"name":"fresh","type":"apikey","platform":"opencode_go","credentials":{"api_key":key},"extra":{"opencode_go_usage_snapshot":{"status":"ok","last_attempt_at":now}}},
        {"name":"sibling","type":"apikey","platform":"anthropic","credentials":{"api_key":key,"base_url":"https://opencode.ai/zen/go"}},
        {"name":"zen","type":"apikey","platform":"opencode_go","credentials":{"api_key":key,"account_mode":"zen"}}
    ]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(data), token)
            .await
            .1["data"]["account_created"],
        3
    );
    let path = async |name: &str| {
        let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name=?")
            .bind(name)
            .fetch_one(&db)
            .await
            .unwrap();
        format!("admin/accounts/{id}/opencode-go-usage/refresh")
    };
    for name in ["fresh", "sibling", "zen"] {
        retired
            .check("POST", &path(name).await, Some(json!({})))
            .await;
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        3
    );
}

#[tokio::test]
async fn ollama_refresh_settings_keep_their_own_bounds_storage_and_admin_permissions() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let original = json!({"enabled":false,"interval_minutes":60,"debounce_minutes":1}).to_string();
    sqlx::query("INSERT OR REPLACE INTO ollama_cloud_usage_settings(name,value) VALUES('ollama_cloud_usage_settings',?)").bind(&original).execute(&db).await.unwrap();
    let path = "admin/accounts/ollama-cloud-usage/settings";
    retired.check("GET", path, None).await;
    for minutes in [0, 30, 90, 1441] {
        retired
            .check(
                "PUT",
                path,
                Some(json!({"enabled":true,"interval_minutes":minutes})),
            )
            .await;
    }
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT value FROM ollama_cloud_usage_settings")
            .fetch_all(&db)
            .await
            .unwrap(),
        [original]
    );
}

#[tokio::test]
async fn ollama_usage_editor_requires_admin_and_exposes_only_eligible_official_mounts() {
    let (_dir, app, db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let key = uuid::Uuid::now_v7().to_string();
    let rows=["https://ollama.com/v1","https://ollama.com/v1/"].into_iter().enumerate()
        .map(|(i,base)|json!({"name":format!("mount-{i}"),"platform":"openai","type":"apikey","credentials":{"api_key":key,"base_url":base}})).collect::<Vec<_>>();
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(json!({"data":{"proxies":[],"accounts":rows}})),
            token
        )
        .await
        .1["data"]["account_created"],
        2
    );
    // Stale provider indexes must neither break the OpenAI directory nor be rewritten.
    let stale = "a".repeat(64);
    sqlx::query("UPDATE upstream_account_data SET ollama_usage_group=?,opencode_usage_group=?")
        .bind(&stale)
        .bind(&stale)
        .execute(&db)
        .await
        .unwrap();
    let (status, directory) = api(&app, "GET", LIST, None, token).await;
    assert_eq!(status, 200);
    assert_eq!(directory["data"]["total"], 2);
    for account in directory["data"]["items"].as_array().unwrap() {
        assert!(account.get("ollama_cloud_usage").is_none());
        assert!(account.get("opencode_go_usage").is_none());
    }
    for name in ["mount-0", "mount-1"] {
        let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name=?")
            .bind(name)
            .fetch_one(&db)
            .await
            .unwrap();
        let path = format!("{LIST}/{id}/ollama-cloud-usage");
        let snapshot = || {
            sqlx::query_scalar::<_, Vec<u8>>(
                "SELECT envelope FROM upstream_account_data WHERE account_id=?",
            )
            .bind(&id)
            .fetch_one(&db)
        };
        let before = snapshot().await.unwrap();
        for (method, suffix, body) in [
            ("GET", "", None),
            ("PUT", "/auto-refresh", Some(json!({"enabled":true}))),
            ("PUT", "/session", Some(json!({"session":"synthetic"}))),
            ("DELETE", "/session", None),
        ] {
            retired
                .check(method, &format!("{path}{suffix}"), body)
                .await;
        }
        assert!(before == snapshot().await.unwrap());
        let (status, row) = api(&app, "GET", &format!("{LIST}/{id}"), None, token).await;
        assert_eq!(status, 200);
        assert!(row["data"].get("ollama_cloud_usage").is_none());
        assert!(
            row["data"]["credentials"]["base_url"]
                .as_str()
                .unwrap()
                .starts_with("https://ollama.com/v1")
        );
        let retained: bool = sqlx::query_scalar("SELECT ollama_usage_group=? AND opencode_usage_group=? FROM upstream_account_data WHERE account_id=?")
            .bind(&stale).bind(&stale).bind(&id).fetch_one(&db).await.unwrap();
        assert!(retained);
        assert_eq!(row["data"]["platform"], "openai");
        assert!(!row.to_string().contains(&key));
    }
}

#[tokio::test]
async fn ollama_manual_refresh_checks_access_mount_and_session_before_sending() {
    let (_dir, app, _db) = fixture().await;
    let retired = RetiredRoutes::new(&app).await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    for base in ["https://ollama.com/v1", "https://ollama.com/v1/"] {
        let (status,result)=api(&app,"POST",LIST,Some(json!({"name":"fixture","platform":"openai","type":"apikey","credentials":{"base_url":base,"api_key":uuid::Uuid::now_v7().to_string()}})),token).await;
        assert_eq!(status, 200);
        let id = result["data"]["id"].as_str().unwrap();
        retired
            .check(
                "POST",
                &format!("{LIST}/{id}/ollama-cloud-usage/refresh"),
                Some(json!({})),
            )
            .await;
        let (code, stored) = api(&app, "GET", &format!("{DATA}?ids={id}"), None, token).await;
        assert_eq!(code, 200);
        assert_eq!(
            stored["data"]["accounts"][0]["credentials"]["base_url"],
            base
        );
    }
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn billing_probe_binding_checks_identity_and_restores_only_source_observations() {
    use sha2::{Digest, Sha256};
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let source = uuid::Uuid::now_v7();
    let old = uuid::Uuid::now_v7();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(source.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(old.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(source.to_string())
        .execute(&db)
        .await
        .unwrap();
    let creds = json!({"base_url":"https://fixture.invalid/tenant","api_key":uuid::Uuid::now_v7().to_string(),
        "header_override_enabled":true,"header_overrides":{"X-Team":"fixture"}});
    let snapshot = json!({"status":"failed","received_at":"2026-01-01T00:00:00Z","fresh_until":"2026-01-01T01:00:00Z",
        "next_probe_at":"2026-01-01T00:30:00Z","data":{"billing_scope":"token","resolved_rate_multiplier":0.25,"peak_rate_enabled":false},"failure_count":1});
    let frame = json!({"account":old,"platform":"openai","kind":"apikey","credentials":creds,"rate_multiplier":1.25,"proxy":null,
        "values":{"upstream_billing_probe":snapshot,"upstream_billing_probe_enabled":false,"upstream_billing_rate_sync_enabled":false}});
    let mut conn = db.acquire().await.unwrap();
    store
        .archive_billing_probe(&mut conn, source, &serde_json::to_vec(&frame).unwrap())
        .await
        .unwrap();
    drop(conn);
    let row = json!({"name":"restored","type":"apikey","platform":"openai","credentials":creds,"rate_multiplier":1.25,
        "extra":{"upstream_billing_probe_enabled":true,"upstream_billing_rate_sync_enabled":true,"upstream_billing_probe":{"status":"ok"}}});
    let request = |row, proxies| {
        let data = json!({"accounts":[row],"proxies":proxies});
        json!({"migration_origin":{"source_id":source,"source_account_id":old,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))},"data":data})
    };
    let send = |input| api(&app, "POST", DATA, Some(input), jwt);
    for (pointer, value) in [
        ("/credentials/api_key", json!("different")),
        ("/credentials/base_url", json!("https://other.invalid")),
        ("/credentials/header_overrides/X-Team", json!("other")),
        ("/rate_multiplier", json!(0)),
    ] {
        let mut changed = row.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        let (s, error) = send(request(changed, json!([]))).await;
        assert_eq!(s, 409);
        assert_eq!(error["reason"], "MIGRATION_BILLING_PROBE_CONFLICT");
    }
    let mut proxied = row.clone();
    proxied["proxy_key"] = json!("synthetic-proxy");
    assert_eq!(send(request(proxied,json!([{"protocol":"http","host":"127.0.0.1","port":9999,"proxy_key":"synthetic-proxy"}]))).await.0,409);
    assert_eq!(sqlx::query_as::<_,(i64,i64,i64)>("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM account_import_origins)").fetch_one(&db).await.unwrap(),(0,0,0));
    let input = request(row, json!([]));
    let (s, result) = send(input.clone()).await;
    assert_eq!(s, 200);
    let id = result["data"]["migration_binding"]["account_id"]
        .as_str()
        .unwrap();
    let path = format!("{LIST}/{id}");
    let details = api(&app, "GET", &path, None, jwt).await.1;
    let extra = &details["data"]["extra"];
    assert_eq!(extra["upstream_billing_probe"], snapshot);
    assert_eq!(extra["upstream_billing_probe_enabled"], false);
    assert_eq!(extra["upstream_billing_rate_sync_enabled"], false);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"upstream_billing_probe_enabled":true})),
            jwt
        )
        .await
        .0,
        200
    );
    sqlx::query("DELETE FROM account_import_receipts")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(send(input).await.1, result);
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["extra"]["upstream_billing_probe_enabled"],
        true
    );
    let bulk_path = format!("{LIST}/bulk-update");
    let bulk = |v| api(&app, "POST", &bulk_path, Some(v), jwt);
    let transport = json!({"openai_passthrough":false,"openai_oauth_passthrough":false,
        "openai_apikey_responses_websockets_v2_mode":"http_bridge","openai_apikey_responses_websockets_v2_enabled":true});
    assert_eq!(
        bulk(json!({"account_ids":[id],"extra":transport})).await.0,
        200
    );
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(detail["data"]["extra"]["upstream_billing_probe"], snapshot);
    for (key, value) in transport.as_object().unwrap() {
        assert_eq!(detail["data"]["extra"].get(key), Some(value));
    }
    // Bulk writes invalidate by field presence, even if the old URL is submitted again.
    assert_eq!(
        bulk(json!({"filters":{"search":"restored"},"credentials":{"base_url":creds["base_url"]}}))
            .await
            .1["data"]["success"],
        1
    );
    let detail = api(&app, "GET", &path, None, jwt).await.1;
    assert!(detail["data"]["extra"]["upstream_billing_probe"].is_null());
    assert_eq!(
        detail["data"]["extra"]["upstream_billing_probe_enabled"],
        true
    );
    assert_eq!(detail["data"]["credentials_status"]["has_api_key"], true);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn bound_account_restores_source_protection_and_current_job_only_on_first_import() {
    use sha2::{Digest, Sha256};
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let source = uuid::Uuid::now_v7();
    let old = uuid::Uuid::now_v7();
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(source.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(old.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(source.to_string())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_account_kinds(account_id,platform,account_type,protection_snapshot,fingerprint_snapshot) VALUES(?,'anthropic','oauth',x'',x'')").bind(old.to_string()).execute(&db).await.unwrap();
    let tag = store.legacy_anthropic_session_tag("synthetic-bound-session");
    let expires_ms: i64 = sqlx::query_scalar("SELECT (unixepoch()+3600)*1000+321")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_anthropic_session_buckets VALUES(?,?)")
        .bind(old.to_string())
        .bind(expires_ms)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_anthropic_sessions VALUES(?,?,unixepoch())")
        .bind(old.to_string())
        .bind(&tag)
        .execute(&db)
        .await
        .unwrap();
    for (group, deadline) in [("", expires_ms), ("expired-fixture", 1)] {
        sqlx::query("INSERT INTO legacy_anthropic_bindings VALUES(?,?,?,?)")
            .bind(group)
            .bind(&tag)
            .bind(old.to_string())
            .bind(deadline)
            .execute(&db)
            .await
            .unwrap();
    }
    let marker = json!({"enabled":true,"mode":"legacy","max_concurrency":4});
    let pack_extra = |extra: Value| {
        let data = json!({"proxies":[],"accounts":[{"name":"synthetic-protection","platform":"anthropic","type":"oauth",
            "concurrency":4,"credentials":{"access_token":"synthetic-import-only"},"extra":extra}]});
        json!({"data":data,"migration_origin":{"source_id":source,"source_account_id":old,"sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))}})
    };
    let pack = |marker: Value| pack_extra(json!({"anti_degrade":marker}));
    let preflight = "admin/accounts/data/preflight";
    let conflict = async |path: &str, marker: Value| {
        let (status, error) = api(&app, "POST", path, Some(pack(marker)), jwt).await;
        assert_eq!(
            (status, error["reason"].as_str()),
            (409, Some("MIGRATION_ACCOUNT_PROTECTION_CONFLICT"))
        );
    };
    conflict(preflight, marker.clone()).await;
    let mut archived = marker.clone();
    archived["prev"] = json!({"concurrency":2.0});
    let bytes = serde_json::to_vec(&json!({"account":old,"values":{"anti_degradation":true,"protection_scope":"legacy","anti_degrade":archived}})).unwrap();
    let mut conn = db.acquire().await.unwrap();
    assert!(
        store
            .archive_account_protection(&mut conn, uuid::Uuid::now_v7(), &bytes)
            .await
            .is_err()
    );
    store
        .archive_account_protection(&mut conn, source, &bytes)
        .await
        .unwrap();
    drop(conn);
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let run = uuid::Uuid::now_v7();
    let snapshot = json!({"id":run,"status":"queued","model":"fixture","api_key_id":uuid::Uuid::now_v7(),
        "started_at":now,"expires_at":now+chrono::Duration::hours(1)});
    let fingerprint_conflict = async |path: &str, supplied: Value| {
        let input = pack_extra(json!({"model_fingerprint":supplied}));
        let (status, error) = api(&app, "POST", path, Some(input), jwt).await;
        assert_eq!(
            (status, error["reason"].as_str()),
            (409, Some("MIGRATION_ACCOUNT_FINGERPRINT_CONFLICT"))
        );
    };
    fingerprint_conflict(preflight, snapshot.clone()).await;
    fingerprint_conflict(DATA, Value::Null).await;
    let frame = serde_json::to_vec(&json!({"account":old,"values":{"model_fingerprint":snapshot}}))
        .unwrap();
    let mut conn = db.acquire().await.unwrap();
    store
        .archive_account_fingerprint(&mut conn, source, &frame)
        .await
        .unwrap();
    drop(conn);
    for field in ["id", "api_key_id", "status"] {
        let mut stale = snapshot.clone();
        stale[field] = if field == "status" {
            json!("completed")
        } else {
            json!(uuid::Uuid::now_v7())
        };
        fingerprint_conflict(preflight, stale.clone()).await;
        fingerprint_conflict(DATA, stale).await;
    }
    for value in [json!({"concurrency":3}), Value::Null] {
        let mut changed = marker.clone();
        changed["prev"] = value;
        for path in [preflight, DATA] {
            conflict(path, changed.clone()).await;
        }
    }
    let mut same = marker.clone();
    same["prev"] = json!({"concurrency":2});
    assert_eq!(
        api(&app, "POST", preflight, Some(pack(same)), jwt).await.0,
        200
    );
    assert_eq!(
        api(&app, "POST", preflight, Some(pack(marker.clone())), jwt)
            .await
            .0,
        200
    );
    assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT (SELECT count(*) FROM account_import_origins),(SELECT count(*) FROM upstream_accounts)").fetch_one(&db).await.unwrap(),(0,0));
    let minute: i64 = sqlx::query_scalar(
        "INSERT INTO legacy_anthropic_rpm VALUES(?,unixepoch()/60,7) RETURNING minute",
    )
    .bind(old.to_string())
    .fetch_one(&db)
    .await
    .unwrap();
    let input = pack(marker);
    let local = uuid::Uuid::now_v7().to_string();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'local','anthropic','oauth')")
        .bind(&local).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO anthropic_session_bindings(group_key,session_tag,account_id,expires_at) VALUES(?,?,?,unixepoch()+3600)")
        .bind(&group).bind(&tag).bind(&local).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_anthropic_bindings VALUES(?,?,?,?)")
        .bind(&group)
        .bind(&tag)
        .bind(old.to_string())
        .bind(expires_ms)
        .execute(&db)
        .await
        .unwrap();
    let (status, preview) = api(&app, "POST", preflight, Some(input.clone()), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        preview["data"]["anthropic_capacity"]["session_members_restored"],
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM anthropic_session_buckets")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let (status, result) = api(&app, "POST", DATA, Some(input.clone()), jwt).await;
    assert_eq!(status, 200);
    let id = result["data"]["migration_binding"]["account_id"]
        .as_str()
        .unwrap();
    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM active_anthropic_session_activity WHERE account_id=? AND session_tag=?")
        .bind(id).bind(&tag).fetch_one(&db).await.unwrap();
    assert_eq!(active, 1);
    let bindings: Vec<(String,i64)> = sqlx::query_as("SELECT group_key,imported_expires_ms FROM anthropic_session_bindings WHERE account_id=? AND session_tag=?")
        .bind(id).bind(&tag).fetch_all(&db).await.unwrap();
    assert_eq!(bindings, vec![(String::new(), expires_ms)]);
    let capacity = &result["data"]["migration_binding"]["anthropic_capacity"];
    assert_eq!(capacity["bindings_expired"], 1);
    assert_eq!(capacity["bindings_restored"], 1);
    assert_eq!(capacity["bindings_kept_on_destination"], 1);
    let applied_minute = capacity["as_of_ms"].as_i64().unwrap() / 60_000;
    let requests = sqlx::query_scalar::<_, i64>(
        "SELECT requests FROM anthropic_account_rpm WHERE account_id=?",
    )
    .bind(id)
    .fetch_optional(&db)
    .await
    .unwrap();
    assert_eq!(requests, (applied_minute == minute).then_some(7));
    assert_eq!(capacity["restored_minute_requests"], json!(requests));
    sqlx::query("DELETE FROM anthropic_session_buckets WHERE account_id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("{LIST}/{id}");
    let state = async || {
        sqlx::query_as::<_,(String,Vec<u8>,i64)>("SELECT updated_at,envelope,(SELECT count(*) FROM account_scheduler_events WHERE account_id=?1) FROM upstream_account_data WHERE account_id=?1")
        .bind(id).fetch_one(&db).await.unwrap()
    };
    let root = format!("{path}/model-fingerprint");
    // The archived fingerprint and protection policy remain available to backups,
    // but cannot enter the active job queue or be changed through admin actions.
    let archive = async || {
        let (status, data) = api(&app, "GET", &format!("{DATA}?ids={id}"), None, jwt).await;
        assert_eq!(status, 200);
        data["data"]["accounts"][0].clone()
    };
    let saved = archive().await;
    assert_eq!(saved["concurrency"], 4);
    assert_eq!(saved["extra"]["anti_degrade"]["mode"], "legacy");
    assert_eq!(saved["extra"]["model_fingerprint"]["id"], run.to_string());
    assert_eq!(saved["extra"]["model_fingerprint"]["status"], "queued");
    let before = state().await;
    for (method, route, body) in [
        ("GET", root.clone(), None),
        ("POST", format!("{root}/{run}/cancel"), None),
        ("POST", format!("{path}/anti-degrade/apply"), None),
        (
            "POST",
            format!("{path}/anti-degrade/revert"),
            Some(json!({"confirm_disable":true})),
        ),
    ] {
        assert_eq!(api(&app, method, &route, body, jwt).await.0, 404);
        assert!(state().await == before);
    }
    sqlx::query("DELETE FROM account_import_receipts")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", DATA, Some(input), jwt).await.1, result);
    let replayed: i64 =
        sqlx::query_scalar("SELECT count(*) FROM anthropic_session_buckets WHERE account_id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(replayed, 0);
    assert_eq!(api(&app, "GET", &path, None, jwt).await.0, 404);
    assert!(archive().await == saved);
    assert!(state().await == before);
}

#[tokio::test]
async fn openai_refresh_validates_account_and_pat_before_rotating_or_writing() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let mut ids = Vec::new();
    for (kind, platform, credentials, reason) in [
        (
            "oauth",
            "openai",
            json!({"email":"fixture@example.test"}),
            "OPENAI_OAUTH_NO_REFRESH_TOKEN",
        ),
        (
            "oauth",
            "openai",
            json!({"openai_auth_mode":"personal_access_token"}),
            "OPENAI_CODEX_PAT_REQUIRED",
        ),
        (
            "oauth",
            "openai",
            json!({"auth_mode":"personalAccessToken","access_token":"invalid-fixture"}),
            "OPENAI_CODEX_PAT_INVALID_PREFIX",
        ),
        (
            "setup-token",
            "openai",
            json!({}),
            "OPENAI_OAUTH_INVALID_ACCOUNT_TYPE",
        ),
    ] {
        let (s, created) = api(
            &app,
            "POST",
            LIST,
            Some(json!({"name":"fixture","type":kind,"platform":platform,
            "credentials":credentials,"extra":{"privacy_mode":"training_off"}})),
            jwt,
        )
        .await;
        assert_eq!(s, 200);
        let id = created["data"]["id"].as_str().unwrap();
        let before: Vec<u8> = sqlx::query_scalar(
            "SELECT credential_tag FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        for path in [
            format!("{LIST}/{id}/refresh"),
            format!("admin/openai/accounts/{id}/refresh"),
        ] {
            assert_eq!(
                api(&app, "POST", &path, None, member["access_token"].as_str())
                    .await
                    .0,
                403
            );
            let (s, e) = api(&app, "POST", &path, None, jwt).await;
            assert_eq!((s, e["reason"].as_str()), (400, Some(reason)));
        }
        let after: Vec<u8> = sqlx::query_scalar(
            "SELECT credential_tag FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(before == after);
        ids.push(id.to_owned());
    }
    let (s, out) = api(
        &app,
        "POST",
        "admin/accounts/batch-refresh",
        Some(json!({"account_ids":ids})),
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(out["data"]["failed"], 4);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account_refresh_attempts")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn openai_account_refresh_rechecks_the_key_and_keeps_an_inflight_grant_leased() {
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::{TcpListener, TcpStream},
        sync::{mpsc, oneshot},
        time::{Duration, timeout},
    };

    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let full = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    type Held = oneshot::Sender<(String, TcpStream)>;
    let (pause_next, mut pauses) = mpsc::channel::<Held>(1);
    let proxy = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let mut conn = BufReader::new(socket);
            let mut line = String::new();
            conn.read_line(&mut line).await.unwrap();
            let mut socket = conn.into_inner();
            if let Ok(hold) = pauses.try_recv() {
                let _ = hold.send((line, socket));
            } else {
                let _ = socket
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        }
    });
    let rows = [
        (
            "metadata",
            json!({"access_token":"synthetic-metadata-token"}),
        ),
        (
            "exchange",
            json!({"refresh_token":"synthetic-exchange-token"}),
        ),
    ]
    .map(|(name, credentials)| {
        json!({"name":name,"platform":"openai","type":"oauth",
        "credentials":credentials,"proxy_key":"loopback","extra":{"privacy_mode":"training_off"}})
    });
    let pack = json!({"data":{"accounts":rows,"proxies":[{"proxy_key":"loopback","name":"loopback",
        "protocol":"http","host":"127.0.0.1","port":port}]}});
    let (status, result) = api(&app, "POST", DATA, Some(pack), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(result["data"]["account_created"], 2);
    let account_id = |name: &'static str| {
        sqlx::query_scalar::<_, String>("SELECT id FROM upstream_accounts WHERE name=?")
            .bind(name)
            .fetch_one(&db)
    };
    let metadata = account_id("metadata").await.unwrap();
    let exchange = account_id("exchange").await.unwrap();
    let refresh = |id: &str, key: &str| {
        let request = Request::post(format!("/api/v1/admin/openai/accounts/{id}/refresh"))
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        let app = app.clone();
        async move {
            let res = app.oneshot(request).await.unwrap();
            let status = res.status().as_u16();
            let body: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
            (status, body)
        }
    };
    for policy in [
        json!({"global_permissions":["openai.tokens.refresh"]}),
        json!({"rules":[{"permissions":["accounts.refresh"],"platforms":["openai"],
            "account_types":["oauth"],"include_ungrouped":true}]}),
    ] {
        let key = issue_admin_key(&app, jwt, policy).await;
        assert_eq!(refresh(&metadata, &key).await.0, 403);
    }

    let limit = Duration::from_secs(10);
    let (status, body) = timeout(limit, refresh(&metadata, &full)).await.unwrap();
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], metadata);
    assert!(!body.to_string().contains("synthetic-metadata-token"));
    let envelope = async |id: &str| {
        sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT envelope FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    for (id, host) in [(&metadata, "chatgpt.com"), (&exchange, "auth.openai.com")] {
        let before = envelope(id).await;
        let actor = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
        let (hold, held) = oneshot::channel();
        pause_next.send(hold).await.unwrap();
        let request = tokio::spawn(refresh(id, &actor));
        let (line, socket) = timeout(limit, held).await.unwrap().unwrap();
        assert!(line.starts_with(&format!("CONNECT {host}:443 ")));
        if id == &metadata {
            let key_id = actor
                .strip_prefix("adm_sc_")
                .unwrap()
                .split_once('_')
                .unwrap()
                .0;
            assert_eq!(
                api(
                    &app,
                    "DELETE",
                    &format!("admin/settings/admin-api-keys/{key_id}"),
                    None,
                    jwt
                )
                .await
                .0,
                200
            );
            drop(socket);
            assert_eq!(timeout(limit, request).await.unwrap().unwrap().0, 401);
        } else {
            request.abort();
            assert!(request.await.unwrap_err().is_cancelled());
            let (status, error) = timeout(limit, refresh(id, &full)).await.unwrap();
            assert_eq!(status, 409);
            assert_eq!(error["reason"], "ACCOUNT_REFRESH_IN_PROGRESS");
            drop(socket);
        }
        timeout(limit, async {
            while sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM account_refresh_attempts WHERE account_id=?)",
            )
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert!(before == envelope(id).await);
    }
    proxy.abort();
}

#[tokio::test]
async fn openai_creation_routes_check_tokens_proxy_and_independent_permissions() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let refresh = "admin/openai/refresh-token";
    let pat = "admin/openai/create-from-codex-pat";
    for route in [refresh, pat] {
        assert_eq!(
            api(
                &app,
                "POST",
                route,
                Some(json!({})),
                member["access_token"].as_str()
            )
            .await
            .0,
            403
        );
    }
    let (s, err) = api(
        &app,
        "POST",
        refresh,
        Some(json!({"refresh_token":" ","rt":null})),
        jwt,
    )
    .await;
    assert_eq!(s, 400);
    assert_eq!(err["message"], "refresh_token is required");
    for (input, status, expected) in [
        (
            json!({"access_token":"fixture","priority":-1}),
            400,
            "priority must be >= 0",
        ),
        (
            json!({"access_token":"fixture","extra":{"openai_long_context_billing_enabled":0}}),
            400,
            "openai_long_context_billing_enabled must be a boolean",
        ),
        (
            json!({"access_token":"fixture","proxy_id":uuid::Uuid::now_v7()}),
            404,
            "proxy not found",
        ),
        (
            json!({"access_token":"fixture"}),
            400,
            "Codex personal access token must start with at-",
        ),
    ] {
        let (s, err) = api(&app, "POST", pat, Some(input), jwt).await;
        assert_eq!(s, status);
        assert_eq!(err["message"], expected);
    }
    for (permission, route, s) in [
        ("proxies.read", refresh, 403),
        ("openai.tokens.refresh", pat, 403),
        ("openai.tokens.refresh", refresh, 400),
    ] {
        let (status,key)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":uuid::Uuid::now_v7(),"enabled":true,"policy":{"global_permissions":[permission]}})),jwt).await;
        assert_eq!(status, 200);
        let req = Request::post(format!("/api/v1/{route}"))
            .header("content-type", "application/json")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::from(
                json!({"rt":"fixture-only","proxy_id":uuid::Uuid::now_v7()}).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status().as_u16(), s);
        if s == 400 {
            let err: Value =
                serde_json::from_slice(&to_bytes(resp.into_body(), 65536).await.unwrap()).unwrap();
            assert_eq!(err["message"], "代理不可用");
        }
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn openai_browser_authorization_checks_state_and_session_before_exchange() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let start = "admin/openai/generate-auth-url";
    let jwt = admin["access_token"].as_str();
    let custom = "http://localhost:9090/fixture?copy=1";
    let (s, scoped) = api(
        &app, "POST", "admin/settings/admin-api-keys",
        Some(json!({"name":"refresh only","enabled":true,"policy":{"global_permissions":["openai.tokens.refresh"]}})),
        jwt,
    ).await;
    assert_eq!(s, 200);
    for route in [
        start,
        "admin/openai/exchange-code",
        "admin/openai/create-from-oauth",
    ] {
        assert_eq!(
            api(
                &app,
                "POST",
                route,
                Some(json!({})),
                member["access_token"].as_str()
            )
            .await
            .0,
            403
        );
        let req = Request::post(format!("/api/v1/{route}"))
            .header("x-api-key", scoped["data"]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            403
        );
    }
    let (status, reply) = api(
        &app,
        "POST",
        start,
        Some(json!({"proxy_id":uuid::Uuid::now_v7()})),
        jwt,
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(reply["reason"], "OPENAI_OAUTH_PROXY_NOT_FOUND");
    for (input, redirect) in [
        (json!({"redirect_uri":custom}), custom),
        (Value::Null, "http://localhost:1455/auth/callback"),
    ] {
        let (status, out) = api(&app, "POST", start, Some(input), jwt).await;
        assert_eq!(status, 200);
        let data = &out["data"];
        assert_eq!(data.as_object().unwrap().len(), 2);
        let id = data["session_id"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        let url = reqwest::Url::parse(data["auth_url"].as_str().unwrap()).unwrap();
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://auth.openai.com"
        );
        assert_eq!(url.path(), "/oauth/authorize");
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["redirect_uri"], redirect);
        assert_eq!(params["state"].len(), 64);
        assert_eq!(params["code_challenge"].len(), 43);
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(params["scope"], "openid profile email offline_access");
        for route in [
            "admin/openai/exchange-code",
            "admin/openai/create-from-oauth",
        ] {
            for (sid, state, reason) in [
                ("missing", "fixture", "OPENAI_OAUTH_SESSION_NOT_FOUND"),
                (id, "different", "OPENAI_OAUTH_INVALID_STATE"),
                (id, &params["state"], "OPENAI_OAUTH_PROXY_NOT_FOUND"),
            ] {
                let payload = json!({"session_id":sid, "code":"local-fixture", "state":state, "proxy_id":uuid::Uuid::now_v7()});
                let (status, out) = api(&app, "POST", route, Some(payload), jwt).await;
                assert_eq!(status, 400);
                assert_eq!(out["reason"], reason);
            }
        }
    }
}

#[tokio::test]
async fn codex_session_import_preserves_refresh_and_separates_workspace_members() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let route = "admin/accounts/import/codex-session";
    let entry = |member: &str, key: &str| json!({"tokens":{"accessToken":key,"refreshToken":"synthetic-renewal"},"account":{"id":"shared"},"user":{"id":member}});
    let first = entry("alice", "synthetic-first");
    let body = json!({"name":"import","content":json!([[first.clone(),first],entry("bob","synthetic-second"),{}]).to_string(),
        "extra":{"privacy_mode":"training_off"},"contents":["  "]});
    assert_eq!(
        api(
            &app,
            "POST",
            route,
            Some(body.clone()),
            login(&app, "b").await["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let (status, out) = api(&app, "POST", route, Some(body), jwt).await;
    assert_eq!(status, 200);
    let result = &out["data"];
    assert_eq!(result["total"], 4);
    assert_eq!(result["created"], 2);
    assert_eq!(result["skipped"], 1);
    assert_eq!(result["failed"], 1);
    assert_eq!(result["items"][2]["name"], "import #3");
    assert_eq!(result["errors"][0]["index"], 4);
    assert!(!out.to_string().contains("synthetic-"));
    let id = result["items"][0]["account_id"].as_str().unwrap();
    let (_, updated) = api(
        &app,
        "POST",
        route,
        Some(json!({"content":"synthetic-first","expires_at":4102444800i64,"priority":8})),
        jwt,
    )
    .await;
    assert_eq!(updated["data"]["updated"], 1);
    assert_eq!(updated["data"]["items"][0]["account_id"], id);
    let (exp, priority): (Option<i64>, i32) =
        sqlx::query_as("SELECT expires_at,priority FROM upstream_account_data WHERE account_id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(exp, None);
    assert_eq!(priority, 8);
    let (status, err) = api(
        &app,
        "POST",
        route,
        Some(json!({"content":"[{\"access_token\":\"synthetic-malformed\"},"})),
        jwt,
    )
    .await;
    assert_eq!(status, 400);
    assert!(!err.to_string().contains("synthetic-malformed"));
}

#[tokio::test]
async fn codex_import_replay_and_failed_update_leave_original_account_intact() {
    let (_dir, app, db) = fixture().await;
    let jwt = login(&app, "a").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let route = "admin/accounts/import/codex-session";
    let content = json!({"accessToken":"synthetic-first","refresh_token":"synthetic-refresh","email":"fixture@example.test","sessionToken":"synthetic-cookie"});
    let input = json!({"content":content.to_string(),"extra":{"privacy_mode":"training_off"}});
    let key = uuid::Uuid::now_v7().to_string();
    let post = |input: &Value| {
        Request::post(format!("/api/v1/{route}"))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {jwt}"))
            .header("idempotency-key", &key)
            .body(Body::from(input.to_string()))
            .unwrap()
    };
    let mut initial = Value::Null;
    for replay in [false, true] {
        let response = app.clone().oneshot(post(&input)).await.unwrap();
        assert_eq!(response.status().as_u16(), 200);
        assert_eq!(
            response.headers().contains_key("x-idempotency-replayed"),
            replay
        );
        let json: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        assert_eq!(json["data"]["created"], 1);
        assert!(!json.to_string().contains("synthetic-"));
        if replay {
            assert_eq!(initial, json);
        } else {
            initial = json;
        }
    }
    let mut different = input;
    different["priority"] = 7.into();
    assert_eq!(
        app.clone()
            .oneshot(post(&different))
            .await
            .unwrap()
            .status()
            .as_u16(),
        409
    );
    let id = initial["data"]["items"][0]["account_id"].as_str().unwrap();
    let select = || {
        sqlx::query_as::<_, (Vec<u8>, i32)>(
            "SELECT envelope,priority FROM upstream_account_data WHERE account_id=?",
        )
        .bind(id)
        .fetch_one(&db)
    };
    let before = select().await.unwrap();
    different["group_ids"] = json!([uuid::Uuid::now_v7()]);
    let (status, reply) = api(&app, "POST", route, Some(different), Some(&jwt)).await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"]["failed"], 1);
    assert!(before == select().await.unwrap());
}

#[tokio::test]
async fn scoped_codex_import_checks_each_write_and_isolates_receipts() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let mut keys = Vec::new();
    for permissions in [
        json!(["accounts.create"]),
        json!([
            "accounts.create",
            "accounts.schedule",
            "accounts.credentials"
        ]),
    ] {
        let (status, result) = api(&app,"POST","admin/settings/admin-api-keys", Some(json!({"name":"import","enabled":true,"policy":{"rules":[{"permissions":permissions,"include_ungrouped":true,"account_types":["oauth"],"platforms":["openai"]}]}})),admin["access_token"].as_str()).await;
        assert_eq!(status, 200);
        keys.push(result["data"]["key"].as_str().unwrap().to_owned());
    }
    let post = async |key: &str, body: &Value, receipt: &str| {
        let req = Request::post("/api/v1/admin/accounts/import/codex-session")
            .header("content-type", "application/json")
            .header("x-api-key", key)
            .header("idempotency-key", receipt)
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let replay = resp.headers().contains_key("x-idempotency-replayed");
        let reply: Value =
            serde_json::from_slice(&to_bytes(resp.into_body(), 65536).await.unwrap()).unwrap();
        (status, reply, replay)
    };
    let data = json!({"content":"import-fixture","name":"fixture-name","expires_at":4102444800i64,"group_ids":[]});
    let (status, denied, _) = post(&keys[0], &data, "shared-receipt").await;
    assert_eq!(status, 200);
    assert_eq!(denied["data"]["failed"], 1);
    assert_eq!(denied["data"]["errors"][0]["message"], "操作未授权");
    let (status, created, replay) = post(&keys[1], &data, "shared-receipt").await;
    assert_eq!(status, 200);
    assert!(!replay);
    assert_eq!(created["data"]["created"], 1);
    assert!(!created.to_string().contains("fixture"));
    assert_eq!(
        post(&keys[1], &data, "shared-receipt").await,
        (200, created.clone(), true)
    );
    let mut update = data.clone();
    update["rate_multiplier"] = 2.into();
    assert_eq!(post(&keys[1], &update, "").await.1["data"]["failed"], 1);
    update["rate_multiplier"] = 1.into();
    let updated = post(&keys[1], &update, "").await.1;
    assert_eq!(updated["data"]["updated"], 1);
    assert_eq!(
        updated["data"]["items"][0]["account_id"],
        created["data"]["items"][0]["account_id"]
    );
    update["proxy_mode"] = "direct".into();
    assert_eq!(post(&keys[1], &update, "").await.1["data"]["failed"], 1);
    update["group_ids"] = Value::Null;
    assert_eq!(post(&keys[1], &update, "").await.0, 400);
}

#[tokio::test]
async fn scoped_codex_groups_preserve_hidden_memberships_and_filter_candidates() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let route = "admin/accounts/import/codex-session";
    let ids = [
        uuid::Uuid::now_v7().to_string(),
        uuid::Uuid::now_v7().to_string(),
        uuid::Uuid::now_v7().to_string(),
    ];
    let [source, target, hidden] = &ids;
    for id in &ids {
        sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,?,'openai')")
            .bind(id)
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
    }
    let entry = |who: &str| {
        json!({"access_token":format!("synthetic-{who}"),"refresh_token":"synthetic-renewal","user_id":who}).to_string()
    };
    let create = async |who: &str, groups: Value| {
        let (s,r)=api(&app,"POST",route,Some(json!({"content":entry(who),"group_ids":groups,"extra":{"privacy_mode":"training_off"}})),jwt).await;
        assert_eq!(s, 200);
        r["data"]["items"][0]["account_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let shared = create("shared", json!([source, hidden])).await;
    let outside = create("outside", json!([hidden])).await;
    let permissions = [
        "accounts.create",
        "accounts.schedule",
        "accounts.credentials",
        "accounts.groups",
    ];
    let policy = json!({"rules":[{"permissions":permissions,"group_ids":[source,target],"platforms":["openai"],"account_types":["oauth"]}]});
    let (s, key) = api(
        &app,
        "POST",
        "admin/settings/admin-api-keys",
        Some(json!({"name":"test","enabled":true,"policy":policy})),
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    let import = async |who: &str, groups: Value| {
        let req = Request::post(format!("/api/v1/{route}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"content":entry(who),"group_ids":groups}).to_string(),
            ))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status().as_u16(), 200);
        serde_json::from_slice::<Value>(&to_bytes(res.into_body(),65536).await.unwrap()).unwrap()["data"].clone()
    };
    let denied = import("shared", json!([hidden])).await;
    assert_eq!(denied["failed"], 1);
    assert!(!denied.to_string().contains(&shared));
    let moved = import("shared", json!([target])).await;
    assert_eq!(moved["updated"], 1);
    assert_eq!(moved["items"][0]["account_id"], shared);
    let groups: Vec<String> = sqlx::query_scalar(
        "SELECT group_id FROM upstream_account_groups WHERE account_id=? ORDER BY priority",
    )
    .bind(&shared)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(groups, [hidden.clone(), target.clone()]);
    let separate = import("outside", json!([source])).await;
    assert_eq!(separate["created"], 1);
    assert!(!separate.to_string().contains(&outside));
}

#[tokio::test]
async fn protection_settings_revert_without_overwriting_later_capacity_edits() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let catalog = "admin/accounts/anti-degrade/strategies";
    assert_eq!(
        api(&app, "GET", catalog, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (_, response) = api(&app, "GET", catalog, None, jwt).await;
    let strategies = response["data"]["strategies"].as_array().unwrap();
    assert_eq!(strategies.len(), 8);
    assert_eq!(strategies[0]["id"], "native_baseline");
    assert_eq!(strategies[0]["apply_supported"], false);
    let rows = json!({"data":{"proxies":[],"accounts":[{"name":"synthetic protection","platform":"openai","type":"apikey","concurrency":0,
        "credentials":{"api_key":"synthetic-protection-only"}}]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(rows), jwt)
            .await
            .1["data"]["account_created"],
        1
    );
    let id: String =
        sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='synthetic protection'")
            .fetch_one(&db)
            .await
            .unwrap();
    let account = format!("admin/accounts/{id}");
    let toggle = format!("{account}/anti-degrade");
    let revert = format!("{toggle}/revert");
    let integrity = format!("{toggle}/integrity");
    assert_eq!(
        api(
            &app,
            "PUT",
            &toggle,
            Some(json!({"enabled":true})),
            user["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    let batch = "admin/accounts/anti-degrade/enable-batch";
    let missing = uuid::Uuid::now_v7().to_string();
    let missing_path = format!("admin/accounts/{missing}/anti-degrade");
    assert_eq!(
        api(&app, "GET", &toggle, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(api(&app, "GET", &missing_path, None, jwt).await.0, 404);
    let (status, unknown) = api(
        &app,
        "GET",
        &format!("{missing_path}?mode=unknown"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(unknown["reason"], "UNKNOWN_PROTECTION_STRATEGY");
    let snapshot = async || {
        sqlx::query_as::<_, (String, Vec<u8>)>(
            "SELECT updated_at,envelope FROM upstream_account_data WHERE account_id=?",
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let apply = format!("{toggle}/apply");
    let before_apply = snapshot().await;
    assert_eq!(
        api(&app, "POST", &apply, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{missing_path}/apply?mode=unknown"),
            None,
            jwt
        )
        .await
        .0,
        404
    );
    for (suffix, reason) in [
        ("?mode=unknown", "UNKNOWN_PROTECTION_STRATEGY"),
        ("", "PROTECTION_NOT_ELIGIBLE"),
        ("?mode=mode1", "PROTECTION_NOT_ELIGIBLE"),
    ] {
        let (status, error) = api(&app, "POST", &format!("{apply}{suffix}"), None, jwt).await;
        assert_eq!((status, error["reason"].as_str()), (400, Some(reason)));
    }
    assert_eq!(
        api(
            &app,
            "POST",
            &format!("{apply}?mode=native_baseline"),
            None,
            jwt
        )
        .await
        .0,
        500
    );
    assert_eq!(snapshot().await, before_apply);
    let edit = async |patch: Value| api(&app, "PUT", &account, Some(patch), jwt).await;
    let invalid_create = json!({"name":"invalid-integrity","platform":"openai","type":"apikey",
        "credentials":{"api_key":"synthetic-invalid-integrity"},"extra":{"request_integrity_mode":"strict"}});
    let (code, invalid) = api(&app, "POST", LIST, Some(invalid_create), jwt).await;
    assert_eq!(code, 400);
    assert_eq!(invalid["reason"], "REQUEST_INTEGRITY_INVALID");
    let before_invalid = snapshot().await;
    let (code, invalid) =
        edit(json!({"name":"rolled-back","extra":{"request_integrity_mode":12}})).await;
    assert_eq!(code, 400);
    assert_eq!(invalid["reason"], "REQUEST_INTEGRITY_INVALID");
    assert_eq!(snapshot().await, before_invalid);
    let (code, detail) = api(&app, "GET", &account, None, jwt).await;
    assert_eq!(code, 200);
    assert_eq!(detail["data"]["name"], "synthetic protection");
    assert_eq!(
        edit(json!({"extra":{"request_integrity_mode":"observe"}}))
            .await
            .0,
        200
    );
    let (code, updated) = edit(json!({"notes":"fixture"})).await;
    assert_eq!(code, 200);
    assert_eq!(
        updated["data"]["extra"]["request_integrity_mode"],
        "observe"
    );
    for extra in [json!({"request_integrity_mode":null}), json!({})] {
        assert_eq!(
            edit(json!({"extra":{"request_integrity_mode":"enforce"}}))
                .await
                .0,
            200
        );
        assert_eq!(edit(json!({"extra":extra})).await.0, 200);
        assert_eq!(
            api(&app, "GET", &toggle, None, jwt).await.1["data"]["runtime"]["integrity_mode"],
            "off"
        );
    }
    let before = snapshot().await;
    for suffix in ["", "?mode=&mode=mode1"] {
        let (status, preview) = api(&app, "GET", &format!("{toggle}{suffix}"), None, jwt).await;
        assert_eq!(status, 200);
        let p = &preview["data"];
        assert_eq!(p["eligible"], false);
        assert!(p["reason"].as_str().unwrap().contains("通用并发保护"));
        assert!(p["issues"].is_null());
        assert_eq!(p["runtime"]["observed"], false);
        assert_eq!(p["runtime"]["account_revision"], before.0);
        assert!(!preview.to_string().contains("synthetic-protection-only"));
    }
    assert_eq!(snapshot().await, before);
    let (status, result) = api(
        &app,
        "POST",
        batch,
        Some(json!({"account_ids":[id,missing,id]})),
        jwt,
    )
    .await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(result["data"]["success_ids"], json!([id]));
    assert_eq!(result["data"]["failures"][&missing], "account not found");
    let (s, r) = api(&app, "PUT", &toggle, Some(json!({"enabled":true})), jwt).await;
    assert_eq!(s, 200, "{r}");
    assert_eq!(r["data"]["protection_scope"], "generic_v1");
    assert_eq!(r["data"]["concurrency"], 16);
    assert_eq!(
        api(&app, "PUT", &account, Some(json!({"concurrency":23,"extra":{"anti_degradation":false,"anti_degrade":null,"protection_scope":"disabled"}})), jwt)
            .await
            .0,
        200
    );
    assert_eq!(
        api(
            &app,
            "POST",
            &revert,
            Some(json!({"confirm_disable":false})),
            jwt
        )
        .await
        .0,
        400
    );
    let (s, r) = api(&app, "PUT", &toggle, Some(json!({"enabled":false})), jwt).await;
    assert_eq!(s, 400);
    assert_eq!(r["reason"], "PROTECTION_CONFIRM_REQUIRED");
    let denied: (String, String) = sqlx::query_as(
        "SELECT extra,request_body FROM audit_logs WHERE action='account.protection.update'
         AND status_code=400 AND extra->>'$.params.id'=? ORDER BY created_us DESC LIMIT 1",
    )
    .bind(&id)
    .fetch_one(&db)
    .await
    .unwrap();
    let audit: Value = serde_json::from_str(&denied.0).unwrap();
    assert_eq!(audit["enabled"], false);
    assert_eq!(audit["confirm"], false);
    assert!(denied.1.is_empty());
    assert_eq!(
        api(
            &app,
            "PUT",
            &integrity,
            Some(json!({"mode":"enforce"})),
            jwt
        )
        .await
        .1["data"]["extra"]["request_integrity_mode"],
        "enforce"
    );
    let (status, preview) = api(
        &app,
        "GET",
        &format!("{toggle}?mode=native_baseline"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let preview = &preview["data"];
    assert_eq!(preview["eligible"], true);
    assert_eq!(preview["changes"][0]["from"], "generic");
    assert_eq!(preview["runtime"]["integrity_mode"], "enforce");
    assert_eq!(preview["runtime"]["concurrency"], 23);
    for _ in 0..2 {
        let (s, r) = api(
            &app,
            "POST",
            &revert,
            Some(json!({"confirm_disable":true})),
            jwt,
        )
        .await;
        assert_eq!(s, 200, "{r}");
        assert_eq!(r["data"]["anti_degradation"], false);
        assert_eq!(r["data"]["protection_scope"], "disabled");
        assert_eq!(r["data"]["extra"]["request_integrity_mode"], "enforce");
        assert_eq!(r["data"]["concurrency"], 23);
    }
    assert_eq!(
        api(
            &app,
            "PUT",
            &integrity,
            Some(json!({"mode":"invalid"})),
            jwt
        )
        .await
        .0,
        400
    );
}

#[tokio::test]
async fn management_key_creation_checks_each_group_and_submitted_field() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let group = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'openai-default','openai')")
        .bind(&group)
        .execute(&db)
        .await
        .unwrap();
    let key = issue_admin_key(
        &app,
        jwt,
        json!({"rules":[{
            "permissions":["accounts.create","accounts.credentials"], "group_ids":[group],
            "include_ungrouped":true,"account_types":["apikey"],"platforms":["openai"]
        }]}),
    )
    .await;
    let full = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    let submit = async |key: &str, path: &str, form: &Value| {
        let req = Request::post(format!("/api/v1/admin/accounts{path}"))
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .header("idempotency-key", "create-fixture")
            .body(Body::from(form.to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let code = res.status().as_u16();
        let replay = res.headers().contains_key("x-idempotency-replayed");
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        (code, replay, body["data"].clone())
    };
    let mut form = json!({"name":"fixture","platform":"openai","type":"apikey",
        "credentials":{"api_key":"synthetic-fixture"}});
    assert_eq!(submit(&key, "", &form).await.0, 400);
    form["group_ids"] = json!([group]);
    for (field, value, status) in [
        (
            "group_ids",
            json!([group, "00000000-0000-7000-8000-000000000001"]),
            403,
        ),
        ("platform", json!("gemini"), 400),
        ("platform", json!("composite"), 400),
        ("type", json!("oauth"), 403),
        ("priority", json!(0), 403),
        ("rate_multiplier", json!(0), 403),
        ("proxy_mode", json!("direct"), 403),
        (
            "credentials",
            json!({"base_url":"https://fixture.invalid"}),
            403,
        ),
        (
            "credentials",
            json!({"model_mapping":{"fixture":"fixture"}}),
            403,
        ),
        ("Status", json!("active"), 400),
    ] {
        let mut invalid = form.clone();
        invalid[field] = value;
        assert_eq!(submit(&key, "", &invalid).await.0, status, "{field}");
    }
    let batch = json!({"accounts":[form]});
    assert_eq!(submit(&key, "/batch", &batch).await.0, 403);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let memberships = async |id: &str| {
        sqlx::query_scalar::<_, String>(
            "SELECT group_id FROM upstream_account_groups WHERE account_id=?",
        )
        .bind(id)
        .fetch_all(&db)
        .await
        .unwrap()
    };
    let (code, replay, created) = submit(&key, "", &form).await;
    assert_eq!((code, replay), (200, false));
    let id = created["id"].as_str().unwrap();
    assert_eq!(created, json!({"id":id,"status":"active"}));
    assert_eq!(memberships(id).await, vec![group.clone()]);
    let (code, replay, again) = submit(&key, "", &form).await;
    assert_eq!((code, replay), (200, false));
    assert_ne!(again["id"], id);
    for empty in [Value::Null, json!([])] {
        form["group_ids"] = empty;
        let (code, _, created) = submit(&key, "", &form).await;
        assert_eq!(code, 200);
        assert!(
            memberships(created["id"].as_str().unwrap())
                .await
                .is_empty()
        );
    }
    let (code, replay, detail) = submit(&full, "", &form).await;
    assert_eq!((code, replay), (200, false));
    assert_eq!(detail["platform"], "openai");
    assert_eq!(
        memberships(detail["id"].as_str().unwrap()).await,
        vec![group]
    );
    assert_eq!(submit(&full, "", &form).await, (200, true, detail));
    let (code, replay, result) = submit(&full, "/batch", &batch).await;
    assert_eq!((code, replay), (200, false));
    assert_eq!(result["success"], 1);
    assert_eq!(submit(&full, "/batch", &batch).await, (200, true, result));
    let second = issue_admin_key(&app, jwt, json!({"full_access":true})).await;
    for (path, payload) in [("", &form), ("/batch", &batch)] {
        let (code, replay, own) = submit(&second, path, payload).await;
        assert_eq!((code, replay), (200, false));
        assert_eq!(
            submit(&second, path, payload).await,
            (200, true, own.clone())
        );
        assert_ne!(submit(&full, path, payload).await.2, own);

        for expected_replay in [false, true] {
            let req = Request::post(format!("/api/v1/admin/accounts{path}"))
                .header("authorization", format!("Bearer {}", jwt.unwrap()))
                .header("content-type", "application/json")
                .header("idempotency-key", "create-fixture")
                .body(Body::from(payload.to_string()))
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), 200);
            assert_eq!(
                res.headers().contains_key("x-idempotency-replayed"),
                expected_replay
            );
        }
    }
    // A local proxy refuses CONNECT. A credential writer without scheduling permission
    // can create an OAuth account and receive the server-observed privacy result.
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let proxy = tokio::spawn(async move {
        let reject = Router::new().fallback(|| async { axum::http::StatusCode::BAD_GATEWAY });
        axum::serve(socket, reject).await.unwrap();
    });
    let (status, local) = api(
        &app,
        "POST",
        "admin/proxies",
        Some(json!({
            "name":"privacy fixture","protocol":"http","host":"127.0.0.1","port":port
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let mut policy = json!({"rules":[{"permissions":["accounts.create","accounts.network","accounts.options.write"],
        "include_ungrouped":true,"platforms":["openai","antigravity"],"account_types":["oauth"]}]});
    let without_credentials = issue_admin_key(&app, jwt, policy.clone()).await;
    policy["rules"][0]["permissions"]
        .as_array_mut()
        .unwrap()
        .push("accounts.credentials".into());
    let writer = issue_admin_key(&app, jwt, policy).await;
    for platform in ["openai", "antigravity"] {
        let mut form = json!({"name":"oauth fixture","platform":platform,"type":"oauth","group_ids":[],
            "proxy_id":local["data"]["id"],"credentials":{"access_token":uuid::Uuid::now_v7(),
            "refresh_token":uuid::Uuid::now_v7(),"id_token":uuid::Uuid::now_v7()}});
        if platform != "openai" {
            for key in [&without_credentials, &writer] {
                assert_eq!(submit(key, "", &form).await.0, 400);
            }
            // The full key already committed a different body for this idempotency key.
            assert_eq!(submit(&full, "", &form).await.0, 409);
            assert_eq!(
                sqlx::query_scalar::<_, i64>(
                    "SELECT count(*) FROM upstream_accounts WHERE platform='antigravity'"
                )
                .fetch_one(&db)
                .await
                .unwrap(),
                0
            );
            continue;
        }
        form["extra"] = json!({"privacy_mode":"training_off"});
        let expected = "training_set_failed";
        assert_eq!(submit(&without_credentials, "", &form).await.0, 403);
        let mut invalid = form.clone();
        invalid["credentials"]["access_token"] = json!([1]);
        assert_eq!(submit(&writer, "", &invalid).await.0, 400);
        let (code, replay, created) = submit(&writer, "", &form).await;
        assert_eq!((code, replay), (200, false));
        let id = created["id"].as_str().unwrap();
        assert_eq!(created, json!({"id":id,"status":"active"}));
        let path = format!("{LIST}/{id}");
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let detail = api(&app, "GET", &path, None, jwt).await.1;
                for field in ["has_access_token", "has_refresh_token", "has_id_token"] {
                    assert_eq!(detail["data"]["credentials_status"][field], true);
                }
                if detail["data"]["extra"]["privacy_mode"] == expected {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("post-commit privacy outcome");
        let rotation = json!({"access_token":uuid::Uuid::now_v7(),"refresh_token":null});
        assert_eq!(
            patch_credentials(&app, &path, &without_credentials, rotation.clone())
                .await
                .0,
            403
        );
        let (status, reply) = patch_credentials(&app, &path, &writer, rotation.clone()).await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"], created);
        let (status, export) = api(&app, "GET", &format!("{DATA}?ids={id}"), None, jwt).await;
        assert_eq!(status, 200);
        let saved = &export["data"]["accounts"][0]["credentials"];
        assert!(saved["access_token"] == rotation["access_token"]);
        assert!(saved.get("refresh_token") == Some(&Value::Null));
        assert!(saved["id_token"] == form["credentials"]["id_token"]);
    }
    proxy.abort();
}
