use super::*;

#[tokio::test]
async fn original_panel_can_manage_plans_and_read_raw_history() -> anyhow::Result<()> {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let jwt = Some(token);
    let member = login(&app, "b").await;
    let accounts = account_batch_reset::seed(&app, token, &["scheduled"]).await;
    let account = &accounts[0];
    let list = format!("admin/accounts/{account}/scheduled-test-plans");
    let root = "admin/scheduled-test-plans";
    assert_eq!(api(&app, "GET", &list, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", &list, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(api(&app, "GET", &list, None, jwt).await, (200, Value::Null));

    for (policy, expected) in [
        (
            json!({"rules":[{"permissions":["accounts.read"],"all_groups":true,"account_types":["oauth"]}]}),
            403,
        ),
        (json!({"full_access":true}), 200),
    ] {
        let input = json!({"name":format!("plan-reader-{expected}"),"enabled":true,"policy":policy,"confirm_full_access":true});
        let (status, issued) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(input),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let req = Request::get(format!("/api/v1/{list}"))
            .header("x-api-key", issued["data"]["key"].as_str().unwrap())
            .body(Body::empty())?;
        assert_eq!(app.clone().oneshot(req).await?.status().as_u16(), expected);
    }

    let form =
        json!({"account_id":account,"model_id":"example","cron_expression":"0 2 * * mon-fri"});
    let (status, plan) = api(&app, "POST", root, Some(form), jwt).await;
    assert_eq!(status, 200);
    let id = plan["id"].as_str().unwrap();
    let path = format!("{root}/{id}");
    assert_eq!(plan["account_id"], *account);
    assert_eq!(plan["enabled"], true);
    assert_eq!(plan["auto_recover"], false);
    assert_eq!(plan["max_results"], 50);
    assert_eq!(plan["last_run_at"], Value::Null);
    assert!(
        plan["next_run_at"]
            .as_str()
            .unwrap()
            .parse::<chrono::DateTime<chrono::Utc>>()
            .is_ok()
    );
    assert_eq!(api(&app, "GET", &list, None, jwt).await.1, json!([plan]));
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"cron_expression":"61 * * * *"})),
            jwt
        )
        .await
        .0,
        400
    );
    assert_eq!(api(&app, "GET", &list, None, jwt).await.1, json!([plan]));
    let changes = json!({"enabled":false,"auto_recover":true,"max_results":0,"model_id":""});
    let (status, changed) = api(&app, "PUT", &path, Some(changes), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(changed["enabled"], false);
    assert_eq!(changed["auto_recover"], true);
    assert_eq!(changed["max_results"], 50);
    assert_eq!(changed["model_id"], "example");
    let history = format!("{path}/results");
    assert_eq!(
        api(&app, "GET", &history, None, jwt).await,
        (200, Value::Null)
    );
    for minute in 0..51 {
        let at = format!("2025-01-02T00:{minute:02}:00Z");
        sqlx::query("INSERT INTO scheduled_test_results(id,plan_id,status,response_text,error_message,latency_ms,created_at) VALUES(?,?,'success','ok','',10,?)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(id).bind(at).execute(&db).await?;
    }
    let (_, latest) = api(&app, "GET", &format!("{history}?limit=1"), None, jwt).await;
    assert_eq!(latest.as_array().unwrap().len(), 1);
    assert_eq!(latest[0]["created_at"], "2025-01-02T00:50:00Z");
    assert_eq!(latest[0]["plan_id"], id);
    assert_eq!(latest[0]["response_text"], "ok");
    assert_eq!(latest[0]["latency_ms"], 10);
    assert_eq!(
        api(&app, "GET", &format!("{history}?limit=invalid"), None, jwt)
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        50
    );
    for _ in 0..2 {
        assert_eq!(
            api(&app, "DELETE", &path, None, jwt).await,
            (200, json!({"message":"deleted"}))
        );
    }
    assert_eq!(
        api(&app, "GET", &history, None, jwt).await,
        (200, Value::Null)
    );
    Ok(())
}

#[tokio::test]
async fn scheduled_plan_id_collision_rolls_back_account_binding() -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let existing = account_batch_reset::seed(&app, jwt.unwrap(), &["existing"]).await;
    let (status, original) = api(
        &app,
        "POST",
        "admin/scheduled-test-plans",
        Some(json!({
            "account_id":existing[0],"cron_expression":"0 3 * * *","enabled":false
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let plan = original["id"].as_str().unwrap();
    let source = uuid::Uuid::now_v7().to_string();
    let old = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,0)")
        .bind(&source)
        .execute(&db)
        .await?;
    sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
        .bind(&source)
        .execute(&db)
        .await?;
    sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
        .bind(&old)
        .execute(&db)
        .await?;
    sqlx::query("INSERT INTO legacy_scheduled_test_manifest VALUES(1,?,1,0)")
        .bind(&source)
        .execute(&db)
        .await?;
    sqlx::query("INSERT INTO pending_scheduled_test_plans VALUES(?,?,'legacy','0 0 * * *',0,1,2,NULL,NULL,'2020-01-01T00:00:00Z','2020-01-01T00:00:00Z')")
        .bind(plan).bind(&old).execute(&db).await?;
    let data = json!({"accounts":[{"name":"bound","platform":"openai","type":"apikey","credentials":{"api_key":"synthetic-test-only"}}],"proxies":[]});
    let form = json!({"migration_origin":{"source_id":source,"source_account_id":old,
        "sha256":hex::encode(Sha256::digest(data.to_string().as_bytes()))},"data":data});
    let bind = async || api(&app, "POST", "admin/accounts/data", Some(form.clone()), jwt).await;
    let (status, error) = bind().await;
    assert_eq!(status, 409);
    assert_eq!(error["reason"], "MIGRATION_SCHEDULED_TEST_CONFLICT");
    let counts = async || {
        sqlx::query_as::<_,(i64,i64,i64)>("SELECT (SELECT count(*) FROM upstream_accounts),(SELECT count(*) FROM account_import_origins),(SELECT count(*) FROM pending_scheduled_test_plans)").fetch_one(&db).await
    };
    assert_eq!(counts().await?, (1, 0, 1));
    let list = format!("admin/accounts/{}/scheduled-test-plans", existing[0]);
    assert_eq!(
        api(&app, "GET", &list, None, jwt).await.1,
        json!([original])
    );
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/scheduled-test-plans/{plan}"),
            None,
            jwt
        )
        .await
        .0,
        200
    );
    let (status, receipt) = bind().await;
    assert_eq!(status, 200);
    assert_eq!(counts().await?, (2, 1, 0));
    assert_eq!(bind().await, (200, receipt.clone()));
    let account = receipt["data"]["migration_binding"]["account_id"]
        .as_str()
        .unwrap();
    let restored = api(
        &app,
        "GET",
        &format!("admin/accounts/{account}/scheduled-test-plans"),
        None,
        jwt,
    )
    .await
    .1;
    assert_eq!(restored.as_array().unwrap().len(), 1);
    assert_eq!(restored[0]["id"], plan);
    assert_eq!(restored[0]["enabled"], false);
    assert_eq!(restored[0]["model_id"], "legacy");
    Ok(())
}
