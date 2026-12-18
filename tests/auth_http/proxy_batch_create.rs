use super::*;

const PATH: &str = "admin/proxies/batch";

#[tokio::test]
async fn batch_authorization_binding_and_legacy_storage() {
    let (_dir, app, db) = fixture().await;
    let member = login(&app, "b").await;
    let admin = login_only(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let first = json!({"PROTOCOL":" unknown ","Host":" 127.0.0.1 ","Port":null,"name":false});
    let input = json!({"PROXIES":[first,null,{"protocol":"http","host":"127.0.0.1"},{"protocol":"http","host":"127.0.0.1","password":" synthetic "}]});
    for (token, status) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (jwt, 423),
    ] {
        assert_eq!(
            api(&app, "POST", PATH, Some(input.clone()), token).await.0,
            status
        );
    }
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    let post = |body| api(&app, "POST", PATH, Some(body), jwt);
    for body in [
        json!({}),
        json!({"proxies":[]}),
        json!({"proxies":[first,{"port":"1"}]}),
        json!({"proxies":[first, []]}),
    ] {
        assert_eq!(post(body).await.0, 400);
    }
    let (status, response) = post(input.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(response["data"], json!({"created":2,"skipped":2}));
    let (id,name,mode,days):(String,String,String,i64)=sqlx::query_as("SELECT id,name,fallback_mode,expiry_warn_days FROM upstream_proxies WHERE protocol='unknown' AND port=0 AND status='active'").fetch_one(&db).await.unwrap();
    assert_eq!((name.as_str(), mode.as_str(), days), ("default", "none", 0));
    let detail = format!("admin/proxies/{id}");
    let (status, edited) = api(
        &app,
        "PUT",
        &detail,
        Some(json!({"name":"odd","status":"inactive"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(edited["data"]["protocol"], "unknown");
    assert_eq!(
        post(input.clone()).await.1["data"],
        json!({"created":0,"skipped":4})
    );
    assert_eq!(api(&app, "DELETE", &detail, None, jwt).await.0, 200);
    assert_eq!(
        post(input).await.1["data"],
        json!({"created":1,"skipped":3})
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM proxy_create_receipts")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn batch_serializes_races_and_commits_each_success() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let row = |port| json!({"protocol":"http","host":"127.0.0.1","port":port});
    let post = |rows| api(&app, "POST", PATH, Some(json!({"proxies":rows})), jwt);
    let (left, right) = tokio::join!(post(vec![row(1)]), post(vec![row(1)]));
    let mut counts = [
        left.1["data"]["created"].as_i64(),
        right.1["data"]["created"].as_i64(),
    ];
    counts.sort();
    assert_eq!(counts, [Some(0), Some(1)]);
    sqlx::query("CREATE TRIGGER reject_ref BEFORE INSERT ON upstream_proxy_refs WHEN (SELECT port FROM upstream_proxies WHERE id=new.proxy_id)=2 BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    assert_eq!(
        post(vec![row(2), row(3)]).await.1["data"],
        json!({"created":1,"skipped":1})
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_proxies WHERE port=2")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    let bad = json!({"protocol":"http","host":"bad\u{0}host","port":1});
    assert_eq!(post(vec![row(4), bad, row(5)]).await.0, 500);
    let ports: Vec<i64> = sqlx::query_scalar("SELECT port FROM upstream_proxies ORDER BY port")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(ports, vec![1, 3, 4]);
    sqlx::query("CREATE TRIGGER revoke AFTER INSERT ON upstream_proxies BEGIN DELETE FROM admin_compliance_receipts; END;").execute(&db).await.unwrap();
    assert_eq!(post(vec![row(6), row(7)]).await.0, 423);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_proxies WHERE port IN (6,7)")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn upgraded_and_edited_file_credentials_match_exactly() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let file_row = json!({"protocol":"http","host":"127.0.0.1","port":42,"username":" padded "});
    let file = json!({"data":{"proxies":[file_row],"accounts":[]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(file), jwt)
            .await
            .1["data"]["proxy_created"],
        1
    );
    sqlx::query("UPDATE upstream_proxies SET auth_match_tag=NULL")
        .execute(&db)
        .await
        .unwrap();
    let old: String = sqlx::query_scalar("SELECT id FROM upstream_proxies")
        .fetch_one(&db)
        .await
        .unwrap();
    let post = |row| api(&app, "POST", PATH, Some(json!({"proxies":[row]})), jwt);
    assert_eq!(post(file_row.clone()).await.1["data"]["created"], 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_proxies WHERE auth_match_tag IS NULL"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        0
    );
    let edited = api(
        &app,
        "PUT",
        &format!("admin/proxies/{old}"),
        Some(json!({"username":"changed"})),
        jwt,
    )
    .await;
    assert_eq!(edited.0, 200);
    let mut row = file_row;
    row["username"] = "changed".into();
    row["protocol"] = "https".into();
    assert_eq!(post(row.clone()).await.1["data"]["skipped"], 1);
    row["port"] = 2147483648_i64.into();
    assert_eq!(post(row).await.0, 500);
    let odd = json!({"protocol":"bad-protocol","port":-1,"host":"127.0.0.1"});
    assert_eq!(post(odd.clone()).await.1["data"]["created"], 1);
    let archive = api(&app, "GET", "admin/proxies/data", None, jwt).await;
    assert!(
        archive.1["data"]["proxies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["protocol"] == "bad-protocol" && r["port"] == -1)
    );
    let file = json!({"data":{"proxies":[odd],"accounts":[]}});
    assert_eq!(
        api(&app, "POST", "admin/proxies/data", Some(file), jwt)
            .await
            .1["data"]["proxy_failed"],
        1
    );
}
