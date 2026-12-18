use super::{api, fixture, login};
use serde_json::json;

#[tokio::test]
async fn legacy_error_reads_require_matching_manifests_even_for_empty_history() {
    let (_tmp, app, db) = fixture().await;
    let identity = login(&app, "b").await;
    let token = identity["access_token"].as_str();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE panel_settings SET allow_user_view_error_requests=1")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_usage_manifest VALUES(1,'original',0,NULL,NULL,'0','0','0')")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_error_manifest VALUES(1,'different',0,0,0,0,0,0,0,NULL,NULL)")
        .execute(&db)
        .await
        .unwrap();
    let (status, v) = api(&app, "GET", "usage/errors", None, token).await;
    assert_eq!(status, 503);
    assert_eq!(v["reason"], "ERROR_HISTORY_INCOMPLETE");
    sqlx::query("UPDATE legacy_error_manifest SET source_id='original'")
        .execute(&db)
        .await
        .unwrap();
    let (status, v) = api(&app, "GET", "usage/errors", None, token).await;
    assert_eq!(status, 200);
    assert_eq!(v["data"]["items"], json!([]));
    sqlx::query("UPDATE panel_settings SET allow_user_view_error_requests=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", "usage/errors", None, token).await.0, 403);
}

#[tokio::test]
async fn error_visibility_auth_scope_filters_and_redacted_details() {
    let (_tmp, app, db) = fixture().await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let (a, b) = (
        admin["access_token"].as_str(),
        user["access_token"].as_str(),
    );
    let route = "usage/errors";
    let flag = json!({"allow_user_view_error_requests":true});
    assert_eq!(api(&app, "GET", route, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", "usage/errors/invalid", None, b).await.0,
        403
    );
    assert_eq!(
        api(&app, "PUT", "admin/settings", Some(flag.clone()), b)
            .await
            .0,
        403
    );
    assert_eq!(
        api(&app, "PUT", "admin/settings", Some(flag), a).await.0,
        200
    );
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["allow_user_view_error_requests"],
        true
    );
    assert_eq!(api(&app, "GET", route, None, b).await.1["data"]["total"], 0);
    let ids: Vec<_> = (0..6).map(|_| uuid::Uuid::now_v7().to_string()).collect();
    let key = uuid::Uuid::now_v7().to_string();
    let other_key = uuid::Uuid::now_v7().to_string();
    for (n, (owner, status, up, count, phase, kind)) in [
        ("b", 502, Some(429), false, "upstream", "rate_limit_error"),
        ("b", 400, None, false, "request", "invalid_request_error"),
        ("a", 400, None, false, "request", "invalid_request_error"),
        ("b", 500, None, true, "internal", "api_error"),
        ("b", 200, Some(503), false, "upstream", "upstream_error"),
        ("b", 200, None, false, "request", "cyber_policy"),
    ]
    .into_iter()
    .enumerate()
    {
        let event_key = if owner == "a" { &other_key } else { &key };
        sqlx::query("INSERT INTO user_error_events(id,user_id,key_id,created_us,status_code,upstream_status_code,is_count_tokens,phase,kind,model,endpoint,platform,message,error_body,stream) VALUES(?,?,?,1735689600000000,?,?,?,?,?,'MODEL_%','/v1/messages','anthropic','Normalized','Public detail',0)").bind(&ids[n]).bind(owner).bind(event_key).bind(status).bind(up).bind(count).bind(phase).bind(kind).execute(&db).await.unwrap();
    }
    for (q, n) in [
        ("", 3),
        ("category=rate_limit", 1),
        ("category=upstream", 1),
        ("category=other", 3),
        ("category=cyber", 1),
        ("status_code=429", 1),
        ("status_code=502", 0),
        ("model=del_%25", 3),
        ("model=mod_l", 0),
        ("model=mo%25l", 0),
        ("model=notthere", 0),
        ("start_date=2025-01-01&end_date=2025-01-01&timezone=UTC", 3),
        ("end_date=2024-12-31&timezone=UTC", 0),
        ("api_key_id=10000000-0000-4000-8000-000000000000", 0),
    ] {
        let (status, v) = api(&app, "GET", &format!("{route}?{q}"), None, b).await;
        assert_eq!(status, 200, "{q}");
        assert_eq!(v["data"]["total"], n, "{q}");
    }
    for (token, id, expected) in [(a, &other_key, 1), (b, &other_key, 0), (b, &key, 3)] {
        let (status, v) = api(
            &app,
            "GET",
            &format!("{route}?api_key_id={id}"),
            None,
            token,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["data"]["total"], expected);
    }
    let list = api(
        &app,
        "GET",
        "usage/errors?sort_by=status_code&sort_order=desc&limit=1&user_id=a",
        None,
        b,
    )
    .await
    .1;
    assert_eq!(list["data"]["pages"], 3);
    assert_eq!(list["data"]["items"].as_array().unwrap().len(), 1);
    let row = &list["data"]["items"][0];
    assert_eq!(row["id"], ids[0]);
    assert_eq!(row["status_code"], 429);
    for field in [
        "user_id",
        "api_key_id",
        "account_id",
        "upstream_endpoint",
        "error_body",
        "upstream_status_code",
    ] {
        assert!(row.get(field).is_none());
    }
    let detail = format!("{route}/{}", ids[0]);
    let v = api(&app, "GET", &detail, None, b).await.1;
    assert_eq!(v["data"]["error_body"], "Public detail");
    assert_eq!(v["data"]["upstream_status_code"], 429);
    assert_eq!(
        api(&app, "GET", &detail, None, a).await,
        api(
            &app,
            "GET",
            &format!("{route}/{}", uuid::Uuid::now_v7()),
            None,
            a
        )
        .await
    );
    assert_eq!(api(&app, "GET", &detail, None, a).await.0, 404);
    for path in [
        "usage/errors/invalid",
        "usage/errors?api_key_id=oops",
        "usage/errors?status_code=-1",
        "usage/errors?start_date=oops",
    ] {
        assert_eq!(api(&app, "GET", path, None, b).await.0, 400);
    }
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", route, None, b).await.0, 503);
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"allow_user_view_error_requests":false})),
            a
        )
        .await
        .0,
        200
    );
    assert_eq!(api(&app, "GET", &detail, None, b).await.0, 403);
}
