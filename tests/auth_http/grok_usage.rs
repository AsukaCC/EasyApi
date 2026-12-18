use super::*;

#[tokio::test]
async fn imported_grok_windows_keep_their_own_timestamps_in_usage() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let recent = now - chrono::Duration::minutes(10);
    let expired = now - chrono::Duration::hours(25);
    let cases = [
        (
            "explicit",
            json!("SuperGrokPro"),
            json!({"plan_from_45_responses":"SuperGrok",
            "plan_from_45_responses_at":recent,"model":"grok-4.5","tokens":{"limit":53000000},
            "last_headers_seen_at":recent}),
            "supergrok",
        ),
        (
            "fallback",
            json!("SuperGrokPro"),
            json!({"plan_from_45_responses":"SuperGrok",
            "plan_from_45_responses_at":expired,"model":" X-AI/Grok-4.5-20260401 ",
            "requests":{"limit":8300},"last_headers_seen_at":recent}),
            "supergrok_heavy",
        ),
        (
            "missing-time",
            json!("SuperGrokPro"),
            json!({"plan_from_45_responses":"SuperGrokHeavy",
            "model":"grok-4.7","updated_at":recent}),
            "supergrok",
        ),
        (
            "old-headers",
            json!("SuperGrokPro"),
            json!({"model":"grok-4.5","tokens":{"limit":53000000},
            "last_headers_seen_at":expired,"updated_at":recent}),
            "supergrok",
        ),
        ("legacy-label", json!("5"), json!({}), "5"),
        ("legacy-number", json!(5), json!({}), "5"),
    ];
    let accounts: Vec<_> = cases
        .iter()
        .map(|(name, label, snapshot, _)| {
            json!({
                "name":name,"platform":"grok","type":"apikey",
                "credentials":{"api_key":format!("fixture-{name}"),"subscription_tier":label},
                "extra":{"grok_usage_snapshot":snapshot}
            })
        })
        .collect();
    let package = json!({"data":{"proxies":[],"accounts":accounts}});
    for _ in 0..2 {
        let (status, reply) = api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(package.clone()),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"]["account_created"], cases.len());
        assert_eq!(reply["data"]["account_failed"], 0);
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,id FROM upstream_accounts WHERE platform='grok'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows.len(), cases.len());
    let ids: std::collections::HashMap<_, _> = rows.into_iter().collect();
    let (status, batch) = api(
        &app,
        "POST",
        "admin/accounts/usage/batch",
        Some(json!({"account_ids":ids.values().collect::<Vec<_>>()})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    for (name, label, _, expected) in cases {
        let id = ids[name].as_str();
        let (status, single) = api(
            &app,
            "GET",
            &format!("admin/accounts/{id}/usage"),
            None,
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        for view in [&single["data"], &batch["data"]["usage"][id]] {
            assert_eq!(view["subscription_tier"], expected, "{name}");
            assert_eq!(
                view["subscription_tier_raw"],
                label.as_str().unwrap_or(expected),
                "{name}"
            );
        }
    }
}

#[tokio::test]
async fn saved_grok_billing_is_projected_for_individual_and_batch_usage() {
    let (_dir, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let start = now - chrono::Duration::hours(3);
    let end = now + chrono::Duration::hours(2);
    let row = json!({
        "name":"Saved billing fixture","platform":"grok","type":"oauth",
        "credentials":{"subscription_tier":"SuperGrokPro"},
        "extra":{
            "grok_billing_snapshot":{"monthly_limit_cents":15000,"used_cents":3750,"usage_percent":0,
                "status_code":403,"updated_at":start,"partial":true,"failed_windows":["weekly"],
                "period_type":"weekly","period_start":start,"period_end":end,
                "billing_period_start":start,"billing_period_end":end,
                "product_usage":[{"product":"search","usage_percent":0,"private_marker":"omit"}]},
            "grok_usage_snapshot":{"observation_source":"active_probe","status_code":200,
                "updated_at":start,"last_probe_at":start,"headers":{"private_marker":"omit"},
                "tokens":{"limit":100000,"remaining":0,"private_marker":"omit"}}
        }
    });
    let target = accounts::archive_row(&app, &db, jwt, row).await;
    let id = target.as_str();
    let (status, listing) = api(&app, "GET", "admin/accounts", None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(listing["data"]["total"], 0);
    assert_eq!(
        api(&app, "GET", &format!("admin/accounts/{id}"), None, jwt)
            .await
            .0,
        404
    );
    let usage = format!("admin/accounts/{id}/usage");
    let (status, single) = api(&app, "GET", &usage, None, jwt).await;
    assert_eq!(status, 200);
    let (status, batch) = api(
        &app,
        "POST",
        "admin/accounts/usage/batch",
        Some(json!({"account_ids":[id,id]})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    for data in [&single["data"], &batch["data"]["usage"][id]] {
        assert_eq!(data["source"], "passive");
        assert_eq!(data["subscription_tier"], "supergrok");
        assert_eq!(data["grok_quota_snapshot_state"], "billing_observed");
        assert_eq!(
            data["grok_token_quota"],
            json!({"limit":100000,"remaining":0})
        );
        assert_eq!(data["grok_last_status_code"], 200);
        assert!(data.get("is_forbidden").is_none());
        assert!(data.get("grok_local_usage_24h").is_none());
        assert_eq!(data["grok_local_usage_7d"]["requests"], 0);
        assert_eq!(
            data["seven_day"]["window_stats"],
            data["grok_local_usage_7d"]
        );
        assert_eq!(
            data["thirty_day"]["window_stats"],
            data["grok_local_usage_monthly"]
        );
        assert_eq!(data["thirty_day"]["utilization"].as_f64(), Some(25.));
        assert!(!data.to_string().contains("private_marker"));
    }
    let reset = format!("admin/grok/accounts/{id}/reset-quota");
    let (status, reply) = api(&app, "POST", &reset, None, jwt).await;
    assert_eq!(status, 404);
    assert!(reply.is_null());
}

#[tokio::test]
async fn forced_archive_usage_never_rotates_credentials_or_clears_errors() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let id=accounts::archive_row(&app,&db,jwt,json!({"name":"archive","platform":"grok","type":"oauth","credentials":{"access_token":uuid::Uuid::now_v7(),"refresh_token":uuid::Uuid::now_v7(),"expires_at":1},"extra":{"grok_billing_snapshot":{"partial":true,"failed_windows":["weekly"],"monthly_limit_cents":1000,"used_cents":125}}})).await;
    sqlx::query("UPDATE upstream_account_data SET status='error',rate_limit_reset_at=unixepoch()+3600 WHERE account_id=?").bind(&id).execute(&db).await.unwrap();
    let snapshot = async || {
        sqlx::query_as::<_,(Vec<u8>,String,String,i64,i64)>("SELECT envelope,status,updated_at,rate_limit_reset_at,(SELECT COUNT(*) FROM message_calls) FROM upstream_account_data WHERE account_id=?").bind(&id).fetch_one(&db).await.unwrap()
    };
    let before = snapshot().await;
    let (status, single) = api(
        &app,
        "GET",
        &format!("admin/accounts/{id}/usage?force=true"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let (status, batch) = api(
        &app,
        "POST",
        "admin/accounts/usage/batch",
        Some(json!({"account_ids":[id,id],"force":true})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(batch["data"]["errors"], json!({}));
    for view in [&single["data"], &batch["data"]["usage"][&id]] {
        assert_eq!(view["source"], "passive");
    }
    assert!(before == snapshot().await);
}

#[tokio::test]
async fn retired_quota_operations_preserve_paid_observations() {
    let (_dir, app, db) = fixture().await;
    let routes = accounts::RetiredRoutes::new(&app).await;
    let jwt = Some(routes.admin.as_str());
    let snapshot = json!({"used_cents":125,"monthly_limit_cents":1000,"partial":true,"failed_windows":["weekly"]});
    let id=accounts::archive_row(&app,&db,jwt,json!({"name":"history","platform":"grok","type":"oauth","credentials":{"access_token":uuid::Uuid::now_v7()},"extra":{"grok_billing_snapshot":snapshot}})).await;
    for (method, action) in [
        ("GET", "quota"),
        ("POST", "reset-quota"),
        ("POST", "refresh"),
    ] {
        routes
            .check(method, &format!("admin/grok/accounts/{id}/{action}"), None)
            .await;
    }
    let (status, file) = api(
        &app,
        "GET",
        &format!("admin/accounts/data?ids={id}"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert!(file["data"]["accounts"][0]["extra"]["grok_billing_snapshot"] == snapshot);
}

#[tokio::test]
async fn archived_catalog_cannot_sync_or_preview_credentials() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let secret = uuid::Uuid::now_v7().to_string();
    let mapping = json!({"custom":"grok-4.7"});
    let id=accounts::archive_row(&app,&db,jwt,json!({"name":"catalog","platform":"grok","type":"apikey","credentials":{"api_key":secret,"model_mapping":mapping}})).await;
    let preview = "admin/accounts/models/sync-upstream-preview";
    let draft = json!({"platform":"grok","type":"apikey","base_url":"https://example.invalid","api_key":secret});
    let sync = format!("admin/accounts/{id}/models/sync-upstream");
    for (path, body, code) in [(preview, Some(draft), 400), (sync.as_str(), None, 404)] {
        for (token, expected) in [(member["access_token"].as_str(), 403), (jwt, code)] {
            let (status, doc) = api(&app, "POST", path, body.clone(), token).await;
            assert_eq!(status, expected);
            assert!(!doc.to_string().contains(&secret));
        }
    }
    let (_, file) = api(
        &app,
        "GET",
        &format!("admin/accounts/data?ids={id}"),
        None,
        jwt,
    )
    .await;
    assert_eq!(
        file["data"]["accounts"][0]["credentials"]["model_mapping"],
        mapping
    );
}
