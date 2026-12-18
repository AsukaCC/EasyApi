use super::*;

const PATH: &str = "admin/accounts/batch-clear-error";

async fn raw(app: &Router, token: &str, body: Body) -> (u16, Value) {
    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/api/v1/{PATH}"))
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "text/plain")
                .body(body)
                .unwrap(),
        )
        .await
        .unwrap();
    (
        resp.status().as_u16(),
        serde_json::from_slice(&to_bytes(resp.into_body(), 65536).await.unwrap())
            .unwrap_or(Value::Null),
    )
}

pub(super) async fn seed(app: &Router, token: &str, names: &[&str]) -> Vec<String> {
    let accounts: Vec<_> = names.iter().map(|name| json!({"name": name,"platform":"openai","type":"apikey",
        "credentials":{"api_key":uuid::Uuid::now_v7()},"extra":{"model_rate_limits":{"example":{"rate_limit_reset_at":"2030-01-01T00:00:00Z"}}}})).collect();
    let receipt = api(
        app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"proxies":[],"accounts":accounts}})),
        Some(token),
    )
    .await;
    assert_eq!(receipt.1["data"]["account_created"], names.len());
    let list = api(
        app,
        "GET",
        "admin/accounts?sort_by=name&sort_order=asc",
        None,
        Some(token),
    )
    .await;
    list.1["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn batch_reset_requires_admin_and_decodes_the_original_array() {
    let (_dir, app, db) = fixture().await;
    let admin = login_only(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let member = login(&app, "b").await;
    let payload = Some(json!({"account_ids":["bad"]}));
    for (jwt, status) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (Some(token), 423),
    ] {
        assert_eq!(
            api(&app, "POST", PATH, payload.clone(), jwt).await.0,
            status
        );
    }
    admin_compliance::acknowledge_fixture(&app, Some(token)).await;
    for (body, message) in [
        ("", "Invalid request: EOF"),
        ("null", "account_ids is required"),
        ("{}", "account_ids is required"),
        (r#"{"account_ids":[]}"#, "account_ids is required"),
        (
            r#"{"account_ids":["x"],"account_ids":null}"#,
            "account_ids is required",
        ),
        (
            r#"{"account_ids":"x"}"#,
            "Invalid request: json: cannot unmarshal string into Go struct field .account_ids of type []string",
        ),
        (
            r#"{"account_ids":["x",{}]}"#,
            "Invalid request: json: cannot unmarshal object into Go struct field .account_ids of type string",
        ),
    ] {
        let result = raw(&app, token, Body::from(body)).await;
        assert_eq!(result.0, 400);
        assert_eq!(result.1["message"], message);
    }
    let bad_get = api(&app, "GET", PATH, None, Some(token)).await;
    assert_eq!(bad_get.0, 400);
    assert_eq!(bad_get.1["message"], "Invalid account ID");
    let over = raw(&app, token, Body::from(vec![b' '; 8 * 1024 * 1024 + 1])).await;
    assert_eq!(over.0, 413);
    let ids = seed(&app, token, &["A", "B"]).await;
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    let input = format!(
        r#"{{"other":true,"ACCOUNT_IDS":["{}","{}"],"account_ids":[null],"account_ids":[null,null]}} trailing"#,
        ids[0], ids[1]
    );
    let r = raw(&app, token, Body::from(input)).await;
    assert_eq!(r.0, 200);
    assert_eq!(
        r.1["data"],
        json!({"total":2,"failed":0,"success":2,"errors":null})
    );
    let events: i64 = sqlx::query_scalar("SELECT count(*) FROM account_scheduler_events")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(events, 2);
    let conn = db.clone();
    let revoke = Body::from_stream(futures_util::stream::once(async move {
        sqlx::query("DELETE FROM admin_compliance_receipts")
            .execute(&conn)
            .await
            .unwrap();
        Ok::<_, std::convert::Infallible>(axum::body::Bytes::from_static(
            br#"{"account_ids":["invalid"]}"#,
        ))
    }));
    assert_eq!(raw(&app, token, revoke).await.0, 423);
}

#[tokio::test]
async fn batch_reset_counts_each_input_and_rolls_back_only_the_failed_account() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let ids = seed(&app, token, &["A", "B", "C", "D"]).await;
    sqlx::query("DELETE FROM account_scheduler_events WHERE event_type='account_changed'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET schedulable=0,status='error',rate_limit_reset_at=unixepoch()+300,temp_unschedulable_until=unixepoch()+300").execute(&db).await.unwrap();
    sqlx::query("UPDATE upstream_accounts SET deleted_at='archived' WHERE id=?")
        .bind(&ids[2])
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER refuse_one_event BEFORE INSERT ON account_scheduler_events WHEN (SELECT name FROM upstream_accounts WHERE id=NEW.account_id)='B' BEGIN SELECT RAISE(ABORT,'fixture-private'); END").execute(&db).await.unwrap();
    let missing = uuid::Uuid::now_v7().to_string();
    let duplicate = ids[0].replace('-', "").to_uppercase();
    let input = json!({"account_ids":[ids[1],ids[0],missing,ids[2],null,"bad",duplicate]});
    let (code, result) = api(&app, "POST", PATH, Some(input), Some(token)).await;
    assert_eq!(code, 200);
    let d = &result["data"];
    assert_eq!(d["success"], 2);
    assert_eq!(d["failed"], 5);
    assert_eq!(d["total"], 7);
    let errors: std::collections::BTreeMap<_, _> = d["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["account_id"].as_str().unwrap(),
                e["error"].as_str().unwrap(),
            )
        })
        .collect();
    for id in [&ids[2], &missing] {
        assert_eq!(
            errors[id.as_str()],
            r#"error: code=404 reason="ACCOUNT_NOT_FOUND" message="account not found" metadata=map[]"#
        );
    }
    assert_eq!(errors[""], "invalid input syntax for type uuid");
    assert_eq!(errors["bad"], errors[""]);
    assert_eq!(
        errors[ids[1].as_str()],
        "Account or proxy storage unavailable"
    );
    assert!(!result.to_string().contains("fixture-private"));
    let read = async |id: &str| {
        api(
            &app,
            "GET",
            &format!("admin/accounts/{id}"),
            None,
            Some(token),
        )
        .await
        .1["data"]
            .clone()
    };
    let good = read(&ids[0]).await;
    assert_eq!(good["status"], "active");
    assert_eq!(good["schedulable"], false);
    for field in ["temp_unschedulable_until", "rate_limit_reset_at"] {
        assert!(good[field].is_null());
    }
    assert!(good["extra"]["model_rate_limits"].is_null());
    for id in [&ids[1], &ids[3]] {
        let row = read(id).await;
        assert_eq!(row["status"], "error");
        assert!(!row["extra"]["model_rate_limits"].is_null());
        assert!(!row["rate_limit_reset_at"].is_null());
    }
    sqlx::query("DROP TRIGGER refuse_one_event")
        .execute(&db)
        .await
        .unwrap();
    let body = Some(json!({"account_ids":[ids[0],ids[1]]}));
    let (x, y) = tokio::join!(
        api(&app, "POST", PATH, body.clone(), Some(token)),
        api(&app, "POST", PATH, body, Some(token))
    );
    assert_eq!(x, y);
    assert_eq!(
        x.1["data"],
        json!({"total":2,"failed":0,"success":2,"errors":null})
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM account_scheduler_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
    sqlx::query("CREATE TRIGGER revoke_on_reset AFTER UPDATE OF status ON upstream_account_data BEGIN DELETE FROM admin_compliance_receipts; END").execute(&db).await.unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            PATH,
            Some(json!({"account_ids":[ids[0],ids[3]]})),
            Some(token)
        )
        .await
        .0,
        423
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM upstream_account_data WHERE account_id=?"
        )
        .bind(&ids[3])
        .fetch_one(&db)
        .await
        .unwrap(),
        "error"
    );
}
