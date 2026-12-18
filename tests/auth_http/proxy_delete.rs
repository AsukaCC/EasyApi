use super::*;

const ROOT: &str = "admin/proxies";
const BATCH: &str = "admin/proxies/batch-delete";
const IN_USE: &str =
    r#"error: code=409 reason="PROXY_IN_USE" message="proxy is in use by accounts" metadata=map[]"#;

#[tokio::test]
async fn delete_permissions_and_batch_validation_precede_mutation() {
    let (_dir, app, _) = fixture().await;
    let a = login_only(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    let missing = format!("{ROOT}/{}", uuid::Uuid::now_v7());
    for (token, code) in [(None, 401), (b["access_token"].as_str(), 403), (admin, 423)] {
        assert_eq!(api(&app, "DELETE", &missing, None, token).await.0, code);
        assert_eq!(
            api(&app, "POST", BATCH, Some(json!({"ids":["bad"]})), token)
                .await
                .0,
            code
        );
    }
    admin_compliance::acknowledge_fixture(&app, admin).await;
    for data in [
        json!({}),
        json!({"ids":[]}),
        json!({"ids":[1]}),
        json!({"ids":null}),
    ] {
        assert_eq!(api(&app, "POST", BATCH, Some(data), admin).await.0, 400);
    }
    assert_eq!(
        api(&app, "DELETE", "admin/proxies/bad", None, admin)
            .await
            .0,
        400
    );
    let (status, result) = api(&app, "DELETE", &missing, None, admin).await;
    assert_eq!(status, 200);
    assert_eq!(
        result["data"],
        json!({"message":"Proxy deleted successfully"})
    );
}

#[tokio::test]
async fn archive_preserves_historical_links_and_excludes_credentials_from_every_live_lookup() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let alias = uuid::Uuid::now_v7().to_string();
    let reserve = json!({"name":"Reserve","protocol":"http","host":"reserve.invalid","port":80,"proxy_key":alias});
    let account = |name: &str| json!({"name":name,"platform":"openai","type":"apikey","proxy_key":alias,"credentials":{"api_key":uuid::Uuid::now_v7().to_string()}});
    let pack = json!({"data":{"proxies":[reserve,{"name":"Primary","protocol":"http","host":"primary.invalid","port":80,"fallback_mode":"proxy","backup_proxy_name":"Reserve"}],"accounts":[account("old")]}});
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/accounts/data",
            Some(pack.clone()),
            admin
        )
        .await
        .1["data"]["account_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE name='Reserve'")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{ROOT}/{id}");
    let (code, err) = api(&app, "DELETE", &path, None, admin).await;
    assert_eq!(code, 409);
    assert_eq!(err["reason"], "PROXY_IN_USE");
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT auth_sealed FROM upstream_proxies WHERE id=?")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_accounts SET deleted_at=CURRENT_TIMESTAMP WHERE name='old'")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(api(&app, "DELETE", &path, None, admin).await.0, 200);
    }
    assert_eq!(api(&app, "GET", &path, None, admin).await.0, 404);
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"name":"rewrite"})), admin)
            .await
            .0,
        404
    );
    assert_eq!(
        api(&app, "GET", &format!("{path}/stats"), None, admin)
            .await
            .0,
        404
    );
    assert_eq!(
        api(&app, "GET", &format!("{path}/accounts"), None, admin)
            .await
            .1["data"],
        json!([])
    );
    for q in [
        format!("{ROOT}/data?ids={id}"),
        format!("{ROOT}/data?search=Reserve"),
    ] {
        assert_eq!(
            api(&app, "GET", &q, None, admin).await.1["data"]["proxies"],
            json!([])
        );
    }
    let all = api(&app, "GET", &format!("{ROOT}/data"), None, admin)
        .await
        .1;
    assert_eq!(all["data"]["proxies"].as_array().unwrap().len(), 1);
    assert!(all["data"]["proxies"][0].get("backup_proxy_name").is_none());
    let list = api(&app, "GET", ROOT, None, admin).await.1;
    assert_eq!(list["data"]["total"], 1);
    assert_eq!(list["data"]["items"][0]["backup_proxy_id"], id);
    assert_eq!(
        api(&app, "GET", &format!("{ROOT}/all"), None, admin)
            .await
            .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let history:(bool,Vec<u8>,String)=sqlx::query_as("SELECT p.deleted_at IS NOT NULL,p.auth_sealed,a.proxy_id FROM upstream_accounts a JOIN upstream_proxies p ON p.id=a.proxy_id WHERE a.name='old'").fetch_one(&db).await.unwrap();
    assert!(history.0 && history.1 == sealed && history.2 == id);

    // Replaying the original import receipt must not recreate either archived row.
    let replay = api(&app, "POST", "admin/accounts/data", Some(pack), admin).await;
    assert_eq!(replay.1["data"]["proxy_created"], 2);
    assert_eq!(api(&app, "GET", &path, None, admin).await.0, 404);

    let alone = json!({"data":{"proxies":[],"accounts":[account("unknown")]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(alone), admin)
            .await
            .1["data"]["account_failed"],
        1
    );
    let new = json!({"data":{"proxies":[reserve],"accounts":[account("new")]}});
    let out = api(&app, "POST", "admin/accounts/data", Some(new), admin)
        .await
        .1;
    assert_eq!(out["data"]["proxy_created"], 1);
    assert_eq!(out["data"]["account_created"], 1);
    let other: String =
        sqlx::query_scalar("SELECT proxy_id FROM upstream_accounts WHERE name='new'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_ne!(id, other);
}

#[tokio::test]
async fn batch_delete_reports_each_input_in_order_and_retries_after_an_item_error() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let proxies = ["used", "fault", "ok"].map(
        |name| json!({"name":name,"protocol":"http","host":format!("{name}.invalid"),"port":80}),
    );
    let data = json!({"data":{"proxies":proxies,"accounts":[{"name":"bound","platform":"openai","type":"apikey","proxy_key":"http|used.invalid|80||","credentials":{"api_key":uuid::Uuid::now_v7().to_string()}}]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(data), admin)
            .await
            .1["data"]["account_created"],
        1
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_proxies ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let (fault, ok, used) = (&ids[0], &ids[1], &ids[2]);
    let missing = uuid::Uuid::now_v7().to_string();
    let upper = ok.to_ascii_uppercase();
    sqlx::query("CREATE TRIGGER fail_one BEFORE UPDATE ON upstream_proxies WHEN OLD.name='fault' BEGIN SELECT RAISE(ABORT,'internal test marker'); END").execute(&db).await.unwrap();
    let (code, res) = api(
        &app,
        "POST",
        BATCH,
        Some(json!({"ids":[used,fault,"bad",upper,missing,ok,used]})),
        admin,
    )
    .await;
    assert_eq!(code, 200);
    let out = &res["data"];
    assert_eq!(out["deleted_ids"], json!([upper, missing, ok]));
    let skipped = out["skipped"].as_array().unwrap();
    assert_eq!(
        skipped
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![used.as_str(), fault.as_str(), "bad", used.as_str()]
    );
    assert_eq!(skipped[0]["reason"], IN_USE);
    assert!(
        !skipped[1]["reason"]
            .as_str()
            .unwrap()
            .contains("internal test marker")
    );
    assert_eq!(skipped[3]["reason"], IN_USE);
    assert_eq!(
        api(&app, "GET", &format!("{ROOT}/{fault}"), None, admin)
            .await
            .0,
        200
    );
    sqlx::query("DROP TRIGGER fail_one")
        .execute(&db)
        .await
        .unwrap();
    let only = api(&app, "POST", BATCH, Some(json!({"ids":[fault]})), admin)
        .await
        .1;
    assert_eq!(only["data"], json!({"deleted_ids":[fault],"skipped":null}));
    let none = api(&app, "POST", BATCH, Some(json!({"ids":[used]})), admin)
        .await
        .1;
    assert_eq!(
        none["data"],
        json!({"deleted_ids":null,"skipped":[{"id":used,"reason":IN_USE}]})
    );
}

#[tokio::test]
async fn concurrent_import_and_delete_never_bind_a_current_account_to_an_archived_proxy() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let data = json!({"data":{"proxies":[{"name":"race","protocol":"http","host":"race.invalid","port":80}],"accounts":[]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(data), admin)
            .await
            .1["data"]["proxy_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE name='race'")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("{ROOT}/{id}");
    let data = json!({"data":{"proxies":[],"accounts":[{"name":"new","platform":"openai","type":"apikey","proxy_key":"http|race.invalid|80||","credentials":{"api_key":uuid::Uuid::now_v7().to_string()}}]}});
    let (remove, add) = tokio::join!(
        api(&app, "DELETE", &path, None, admin),
        api(&app, "POST", "admin/accounts/data", Some(data), admin)
    );
    assert_eq!(add.0, 200);
    match remove.0 {
        200 => assert_eq!(add.1["data"]["account_failed"], 1),
        409 => assert_eq!(add.1["data"]["account_created"], 1),
        status => panic!("unexpected HTTP {status}"),
    }
    let invalid:i64=sqlx::query_scalar("SELECT count(*) FROM upstream_accounts a JOIN upstream_proxies p ON p.id=a.proxy_id WHERE a.deleted_at IS NULL AND p.deleted_at IS NOT NULL").fetch_one(&db).await.unwrap();
    assert_eq!(invalid, 0);
}

#[tokio::test]
async fn archiving_one_uuid_resolves_a_previously_ambiguous_wire_reference() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let alias = uuid::Uuid::now_v7().to_string();
    let proxies = json!([
        {"name":"A","protocol":"http","host":"shared.invalid","port":80},
        {"name":"B","protocol":"http","host":"other.invalid","port":80,"proxy_key":alias}
    ]);
    let pack = json!({"data":{"proxies":proxies,"accounts":[]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(pack), admin)
            .await
            .1["data"]["proxy_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_proxies ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let path = format!("{ROOT}/{}", ids[1]);
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"host":"shared.invalid"})),
            admin
        )
        .await
        .0,
        200
    );
    assert_eq!(api(&app, "DELETE", &path, None, admin).await.0, 200);
    let imported = ["http|shared.invalid|80||", &alias].map(|reference| {
        json!({
            "name":"after","platform":"anthropic","type":"apikey","proxy_key":reference,
            "credentials":{"api_key":uuid::Uuid::now_v7().to_string()}
        })
    });
    let pack = json!({"data":{"proxies":[],"accounts":imported}});
    let result = api(&app, "POST", "admin/accounts/data", Some(pack), admin)
        .await
        .1;
    assert_eq!(result["data"]["account_created"], 1);
    assert_eq!(result["data"]["account_failed"], 1);
    let bound: String =
        sqlx::query_scalar("SELECT proxy_id FROM upstream_accounts WHERE name='after'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(bound, ids[0]);
}

#[tokio::test]
async fn bulk_delete_rechecks_authorization_before_committing_the_next_uuid() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let proxies = ["first", "second"].map(
        |name| json!({"name":name,"host":format!("{name}.invalid"),"protocol":"http","port":80}),
    );
    let pack = json!({"data":{"proxies":proxies,"accounts":[]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(pack), admin)
            .await
            .1["data"]["proxy_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_proxies ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER withdraw_ack AFTER UPDATE OF deleted_at ON upstream_proxies WHEN OLD.name='first' BEGIN DELETE FROM admin_compliance_receipts; END")
        .execute(&db).await.unwrap();
    let (code, _) = api(&app, "POST", BATCH, Some(json!({"ids":ids})), admin).await;
    assert_eq!(code, 423);
    let current: Vec<String> = sqlx::query_scalar("SELECT name FROM current_upstream_proxies")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(current, vec!["second"]);
}

#[tokio::test]
async fn batch_accepts_go_json_field_spelling_and_clients_without_a_media_type() {
    let (_dir, app, _) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str().unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    for (header, spelling) in [
        (None, "IDs"),
        (Some("text/plain"), "iDS"),
        (Some("application/json"), "Ids"),
    ] {
        let mut req = Request::post("/api/v1/admin/proxies/batch-delete")
            .header("authorization", format!("Bearer {jwt}"));
        if let Some(header) = header {
            req = req.header("content-type", header);
        }
        let body = json!({"unknown":{"flag":"ignored"},spelling:[id]});
        let res = app
            .clone()
            .oneshot(req.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 200);
        let data: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(data["data"], json!({"deleted_ids":[id],"skipped":null}));
    }
}
