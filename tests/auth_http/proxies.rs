use super::*;

const DATA: &str = "admin/proxies/data";
const LIST: &str = "admin/proxies";

#[tokio::test]
async fn import_handles_null_legacy_proxy_fields_at_both_entry_points() {
    for endpoint in [DATA, "admin/accounts/data"] {
        let (_dir, app, db) = fixture().await;
        let admin = login(&app, "a").await;
        let token = admin["access_token"].as_str();
        let mut valid = json!({"PrOtOcOl":"http","HOST":"fixture.example.test","PORT":3128});
        for field in [
            "name",
            "username",
            "password",
            "proxy_key",
            "status",
            "expires_at",
            "fallback_mode",
            "backup_proxy_name",
            "expiry_warn_days",
        ] {
            valid[field.to_ascii_uppercase()] = Value::Null;
        }
        let body = json!({"data":{"tYpE":null,"VeRsiOn":null,"PrOxIeS":[valid,
            {"protocol":null,"host":"example.test","port":3128,"proxy_key":"failed-ref"},
            {"protocol":"http","host":null,"port":3128},
            {"protocol":"http","host":"example.test","port":null}, null],
            "AcCoUnTs":[{"name":"independent","platform":"openai","type":"apikey","credentials":{"api_key":"synthetic-one"}},
            {"name":"dependent","platform":"openai","type":"apikey","credentials":{"api_key":"synthetic-two"},"proxy_key":"failed-ref"}, null]}});
        let (status, reply) = api(&app, "POST", endpoint, Some(body.clone()), token).await;
        assert_eq!(status, 200, "{endpoint}");
        let result = &reply["data"];
        assert_eq!(result["proxy_created"], 1);
        assert_eq!(result["proxy_failed"], 4);
        for (i, msg) in [
            "proxy protocol is required",
            "proxy host is required",
            "proxy port is invalid",
            "proxy protocol is required",
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                result["errors"][i],
                json!({"kind":"proxy","name":format!("#{}",i+2),"message":msg})
            );
        }
        if endpoint == "admin/accounts/data" {
            assert_eq!(result["account_created"], 1);
            assert_eq!(result["account_failed"], 2);
            assert_eq!(
                result["errors"][4]["message"],
                "proxy_key not found or ambiguous"
            );
            assert_eq!(
                result["errors"][5],
                json!({"kind":"account","name":"#3","message":"account name is required"})
            );
        }
        let saved: (String, String, i64) =
            sqlx::query_as("SELECT name,status,expiry_warn_days FROM current_upstream_proxies")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(saved, ("imported-proxy".into(), "active".into(), 0));
        let mut collision = body.clone();
        collision["data"]["PrOxIeS"][0]["Host"] = "other.example.test".into();
        assert_eq!(
            api(&app, "POST", endpoint, Some(collision), token).await.0,
            400
        );
        for (field, value) in [
            ("AcCoUnTs", Value::Null),
            ("PrOxIeS", Value::Null),
            ("EXPORTED_AT", json!({})),
            ("SKIPPED_SHADOWS", json!({})),
            ("VeRsiOn", json!(2)),
            ("tYpE", json!("unsupported")),
            ("accounts", json!([])),
            ("proxies", json!([])),
        ] {
            let mut bad = body.clone();
            bad["data"][field] = value;
            assert_eq!(api(&app, "POST", endpoint, Some(bad), token).await.0, 400);
        }
    }
}

#[tokio::test]
async fn scoped_proxy_candidates_filter_page_sample_and_echo_only_public_fields() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let admin = session["access_token"].as_str();
    let mut rows = Vec::new();
    for (name, status, expires) in [
        ("current", "active", None),
        ("expired", "active", Some(1)),
        ("disabled", "inactive", None),
    ] {
        rows.push(json!({"name":name,"protocol":"http","host":format!("{name}.example.test"),"port":3128,"username":"synthetic","status":status,"expires_at":expires}));
    }
    let (_, imported) = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":rows,"accounts":[]}})),
        admin,
    )
    .await;
    assert_eq!(imported["data"]["proxy_created"], 3);
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM current_upstream_proxies ORDER BY name")
            .fetch_all(&db)
            .await
            .unwrap();
    let (status,key) = api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"proxy reader","enabled":true,"policy":{"global_permissions":["proxies.read"]}})),admin).await;
    assert_eq!(status, 200);
    let get = |suffix: &str| {
        let req = Request::get(format!("/api/v1/{LIST}{suffix}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req)
    };
    for (suffix, count, expected) in [
        ("/all".to_owned(), "1", vec![&ids[0]]),
        (
            "/all?page=2&page_size=1&search=3128".to_owned(),
            "2",
            vec![std::cmp::min(&ids[0], &ids[2])],
        ),
        (
            format!("/all?ids={},{}&ids={}", ids[1], ids[0], ids[1]),
            "2",
            vec![&ids[1], &ids[0]],
        ),
    ] {
        let res = get(&suffix).await.unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["x-total-count"], count);
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        let items = body["data"].as_array().unwrap();
        assert_eq!(items.len(), expected.len());
        for (item, id) in items.iter().zip(expected) {
            assert_eq!(item["id"].as_str(), Some(id.as_str()));
            assert_eq!(item.as_object().unwrap().len(), 7);
            for field in [
                "id",
                "name",
                "host",
                "port",
                "status",
                "protocol",
                "expires_at",
            ] {
                assert!(item.get(field).is_some());
            }
        }
    }
    for (suffix, expected) in [("?page_size=0", 400), ("/all?ids=bad", 400), ("/data", 403)] {
        assert_eq!(get(suffix).await.unwrap().status(), expected);
    }
    let res = get(&format!("/{}", ids[1])).await.unwrap();
    assert_eq!(res.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["data"]["status"], "inactive");
    assert_eq!(body["data"].as_object().unwrap().len(), 7);
    let res = get("?search=EXAMPLE.TEST&page_size=1000").await.unwrap();
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(body["data"]["page_size"], 100);
}

#[tokio::test]
async fn active_proxy_choices_are_unpaged_with_optional_direct_account_count() {
    let (_dir, app, db) = fixture().await;
    let route = "admin/proxies/all";
    let a = login_only(&app, "a").await;
    let admin = a["access_token"].as_str();
    let b = login(&app, "b").await;
    for (tok, status) in [(None, 401), (b["access_token"].as_str(), 403), (admin, 423)] {
        assert_eq!(api(&app, "GET", route, None, tok).await.0, status);
    }
    admin_compliance::acknowledge_fixture(&app, admin).await;
    let req = Request::get("/api/v1/admin/proxies/all")
        .header("authorization", format!("Bearer {}", admin.unwrap()))
        .header("x-api-key", uuid::Uuid::now_v7().to_string())
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 401);
    assert_eq!(
        api(&app, "GET", route, None, admin).await.1["data"],
        json!([])
    );
    let mut rows = Vec::new();
    for i in 0..24 {
        rows.push(json!({"name":format!("proxy-{i:02}"),"host":format!("p{i}.invalid"),"protocol":"http","port":80,"status":if i==23 {"inactive"} else {"active"}}));
    }
    rows[0]["expires_at"] = json!(1);
    let pass = uuid::Uuid::now_v7().to_string();
    rows[22]["password"] = json!(pass);
    let response = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":rows,"accounts":[]}})),
        admin,
    )
    .await;
    assert_eq!(response.1["data"]["proxy_created"], 24);
    sqlx::query("UPDATE upstream_proxies SET created_at='2020-01-'||substr(name,7)||'T00:00:00Z' WHERE name!='proxy-00'").execute(&db).await.unwrap();
    sqlx::query(
        "UPDATE upstream_proxies SET created_at='2019-12-31T00:00:00Z' WHERE name='proxy-00'",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id,deleted_at) SELECT 'live','active','test','upstream',id,NULL FROM upstream_proxies WHERE name='proxy-22' UNION ALL SELECT 'gone','gone','test','upstream',id,'2020-01-01' FROM upstream_proxies WHERE name='proxy-22'").execute(&db).await.unwrap();
    for (suffix, counted) in [
        ("?page_size=1", false),
        ("?with_count=True", false),
        ("?with_count=true&with_count=false", true),
        ("?with_count=false&with_count=true", false),
    ] {
        let (s, r) = api(&app, "GET", &format!("{route}{suffix}"), None, admin).await;
        assert_eq!(s, 200);
        let items = r["data"].as_array().unwrap();
        assert_eq!(items.len(), 23);
        assert!(items.iter().all(|v| v["status"] == "active"
            && v.get("proxy_key").is_none()
            && v.get("auth_sealed").is_none()));
        assert!(
            items
                .iter()
                .filter(|v| v["name"] != "proxy-22")
                .all(|v| v.get("password").is_none())
        );
        assert!(
            items
                .iter()
                .any(|v| v["name"] == "proxy-22" && v["password"].as_str() == Some(pass.as_str()))
        );
        assert!(
            items
                .iter()
                .any(|v| v["name"] == "proxy-00" && !v["expires_at"].is_null())
        );
        assert!(
            items
                .iter()
                .all(|v| v.get("account_count").is_some() == counted)
        );
        if counted {
            assert_eq!(items[0]["name"], "proxy-22");
            assert_eq!(items[0]["account_count"], 1);
            assert_eq!(items[22]["account_count"], 0);
            assert!(
                items
                    .windows(2)
                    .all(|p| p[0]["created_at"].as_str() > p[1]["created_at"].as_str())
            );
        }
    }
    sqlx::query("UPDATE upstream_proxies SET auth_sealed=zeroblob(length(auth_sealed)) WHERE name='proxy-22'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", route, None, admin).await.0, 503);
}

#[tokio::test]
async fn proxy_import_reuse_partial_failure_and_restart() {
    let (dir, app, _) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    let user = b["access_token"].as_str();
    let secret = uuid::Uuid::now_v7().to_string();
    let row = json!({"name":"backup","host":"backup.invalid","protocol":"https","port":1080,"username":"reader","password":secret});
    let mut primary = json!({"name":"main","host":"main.invalid","protocol":"socks5h","port":1081,"fallback_mode":"proxy","backup_proxy_name":"backup","expires_at":1900000000,"expiry_warn_days":3,"status":"expired"});
    let bad =
        json!({"name":"bad","host":"bad.invalid","port":0,"protocol":"http","proxy_key":secret});
    let forward = json!({"name":"forward","host":"forward.invalid","protocol":"http","port":80,"fallback_mode":"proxy","backup_proxy_name":"main"});
    let pack = |rows: Value| json!({"data":{"proxies":rows,"accounts":[]}});
    let payload = pack(json!([forward, row, primary, bad]));
    for (tok, status) in [(None, 401), (user, 403)] {
        assert_eq!(api(&app, "GET", LIST, None, tok).await.0, status);
        assert_eq!(
            api(&app, "POST", DATA, Some(payload.clone()), tok).await.0,
            status
        );
    }
    let (status, v) = api(&app, "POST", DATA, Some(payload.clone()), admin).await;
    assert_eq!(status, 200);
    assert_eq!(v["data"]["proxy_created"], 3);
    assert_eq!(v["data"]["proxy_failed"], 1);
    assert_eq!(v["data"]["errors"].as_array().unwrap().len(), 2);
    assert!(!v.to_string().contains(&secret));
    for ty in ["sub2api-bundle", "sub2api-data", "easysub2api-data"] {
        let mut retry = payload.clone();
        retry["data"]["type"] = ty.into();
        retry["data"]["version"] = 1.into();
        let res = api(&app, "POST", DATA, Some(retry), admin).await;
        assert_eq!(res.1["data"]["proxy_reused"], 3);
        assert_eq!(res.1["data"]["proxy_created"], 0);
    }
    let app = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    let (_, list) = api(
        &app,
        "GET",
        "admin/proxies?sort_by=name&sort_order=asc",
        None,
        admin,
    )
    .await;
    let rows = list["data"]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["name"], "backup");
    assert_eq!(rows[0]["password"].as_str(), Some(secret.as_str()));
    assert_eq!(rows[1]["fallback_mode"], "none");
    assert_eq!(rows[2]["backup_proxy_id"], rows[0]["id"]);
    assert_eq!(rows[2]["expires_at"], "2030-03-17T17:46:40Z");
    assert_eq!(rows[2]["status"], "inactive");
    primary["status"] = "active".into();
    assert_eq!(
        api(&app, "POST", DATA, Some(pack(json!([primary]))), admin)
            .await
            .1["data"]["proxy_reused"],
        1
    );
    let (_, filtered) = api(
        &app,
        "GET",
        "admin/proxies?search=MAIN&protocol=socks5h&status=active&page_size=1",
        None,
        admin,
    )
    .await;
    assert_eq!(filtered["data"]["total"], 1);
    assert_eq!(filtered["data"]["items"][0]["id"], rows[2]["id"]);
    for name in ["app.sqlite", "app.sqlite-wal"] {
        if let Ok(bytes) = std::fs::read(dir.path().join(name)) {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
    }
}

#[tokio::test]
async fn proxy_import_rejects_bad_header_and_rolls_back_database_failure() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let item = |n| json!({"name":n,"host":n,"port":80,"protocol":"http"});
    let rows = json!([item("first"), item("second")]);
    for data in [
        json!({"proxies":rows}),
        json!({"proxies":rows,"accounts":[],"version":2}),
        json!({"proxies":rows,"accounts":[],"type":"unknown"}),
    ] {
        assert_eq!(
            api(&app, "POST", DATA, Some(json!({"data":data})), admin)
                .await
                .0,
            400
        );
    }
    sqlx::query("CREATE TRIGGER injected BEFORE INSERT ON upstream_proxies WHEN NEW.name='second' BEGIN SELECT RAISE(ABORT,'injected'); END").execute(&db).await.unwrap();
    let res = api(
        &app,
        "POST",
        DATA,
        Some(json!({"data":{"proxies":rows,"accounts":[]}})),
        admin,
    )
    .await;
    assert_eq!(res.0, 503);
    assert_eq!(
        api(&app, "GET", LIST, None, admin).await.1["data"]["total"],
        0
    );
}

#[tokio::test]
async fn proxy_import_conflicts_and_count_sort_do_not_cross_identities() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let admin = a["access_token"].as_str();
    let alias = uuid::Uuid::now_v7().to_string();
    let row = |host, name| json!({"name":name,"protocol":"http","port":8080,"host":host});
    let pack = |rows: Value| Some(json!({"data":{"proxies":rows,"accounts":[]}}));
    let mut one = row("one.invalid", "shared");
    one["proxy_key"] = alias.clone().into();
    let submit = pack(json!([one]));
    let (x, y) = tokio::join!(
        api(&app, "POST", DATA, submit.clone(), admin),
        api(&app, "POST", DATA, submit, admin)
    );
    assert_eq!((x.0, y.0), (200, 200));
    assert_eq!(
        x.1["data"]["proxy_created"].as_u64().unwrap()
            + y.1["data"]["proxy_created"].as_u64().unwrap(),
        1
    );
    let mut conflict = row("two.invalid", "foreign");
    conflict["proxy_key"] = alias.clone().into();
    conflict["status"] = "inactive".into();
    let mut ambiguous = row("three.invalid", "ambiguous");
    ambiguous["fallback_mode"] = "proxy".into();
    ambiguous["backup_proxy_name"] = "shared".into();
    let (_, res) = api(
        &app,
        "POST",
        DATA,
        pack(json!([conflict, row("two.invalid", "shared"), ambiguous])),
        admin,
    )
    .await;
    assert_eq!(res["data"]["proxy_failed"], 2);
    assert_eq!(res["data"]["proxy_created"], 1);
    assert!(!res.to_string().contains(&alias));
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id,deleted_at) SELECT 'live','active','test','upstream',id,NULL FROM upstream_proxies WHERE host='one.invalid' UNION ALL SELECT 'archived','gone','test','upstream',id,'2020-01-01' FROM upstream_proxies WHERE host='one.invalid'").execute(&db).await.unwrap();
    let (_, result) = api(
        &app,
        "GET",
        "admin/proxies?sort_by=account_count&page_size=1",
        None,
        admin,
    )
    .await;
    let page = &result["data"];
    assert_eq!(page["total"], 2);
    assert_eq!(page["pages"], 2);
    assert_eq!(page["items"][0]["host"], "one.invalid");
    assert_eq!(page["items"][0]["account_count"], 1);
    assert_eq!(page["items"][0]["status"], "active");
    sqlx::query("UPDATE upstream_proxies SET auth_sealed=(SELECT auth_sealed FROM upstream_proxies WHERE host='one.invalid') WHERE host='two.invalid'").execute(&db).await.unwrap();
    assert_eq!(api(&app, "GET", LIST, None, admin).await.0, 503);
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", LIST, None, admin).await.0, 401);
    assert_eq!(api(&app, "POST", DATA, pack(json!([])), admin).await.0, 401);
    let fresh = login(&app, "a").await;
    assert_eq!(
        api(&app, "GET", LIST, None, fresh["access_token"].as_str())
            .await
            .0,
        403
    );
}

#[tokio::test]
async fn linked_account_summaries_honor_proxy_identity_notes_and_permissions() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let b = login(&app, "b").await;
    let admin = a["access_token"].as_str();
    let missing_path = format!("{LIST}/{}/accounts", uuid::Uuid::now_v7());
    for (token, expected) in [(None, 401), (b["access_token"].as_str(), 403), (admin, 423)] {
        assert_eq!(
            api(&app, "GET", &missing_path, None, token).await.0,
            expected
        );
    }
    admin_compliance::acknowledge_fixture(&app, admin).await;
    assert_eq!(
        api(&app, "GET", &missing_path, None, admin).await.1["data"],
        json!([])
    );
    assert_eq!(
        api(&app, "GET", "admin/proxies/not-an-id/accounts", None, admin).await,
        (400, json!({"code":400,"message":"Invalid proxy ID"}))
    );
    let row = |name: &str, key: &str, notes: Value| json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7().to_string()},"proxy_key":key,"notes":notes});
    let pack = json!({"data":{"proxies":[{"name":"same","port":80,"host":"one.invalid","protocol":"http","proxy_key":"first"},{"name":"same","port":80,"host":"two.invalid","protocol":"http","proxy_key":"other"}],"accounts":[row("zeta","first",json!("review")),row("alpha","first",Value::Null),row("archived","first",Value::Null),row("unrelated","other",Value::Null)]}});
    let res = api(&app, "POST", "admin/accounts/data", Some(pack), admin).await;
    assert_eq!(res.1["data"]["account_created"], 4);
    sqlx::query("UPDATE upstream_accounts SET deleted_at='gone' WHERE name='archived'")
        .execute(&db)
        .await
        .unwrap();
    let pid: String =
        sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE host='one.invalid'")
            .fetch_one(&db)
            .await
            .unwrap();
    let path = format!(
        "{LIST}/%20{}%20/accounts",
        pid.replace('-', "").to_uppercase()
    );
    let (status, body) = api(&app, "GET", &path, None, admin).await;
    assert_eq!(status, 200);
    let expected: Vec<(String, String)> = sqlx::query_as(
        "SELECT id,name FROM upstream_accounts WHERE name IN ('zeta','alpha') ORDER BY id DESC",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let items = expected
        .into_iter()
        .map(|(id, name)| {
            let mut r = json!({"id":id,"name":name,"type":"apikey","platform":"openai"});
            if name == "zeta" {
                r["notes"] = json!("review");
            }
            r
        })
        .collect::<Vec<_>>();
    assert_eq!(body["data"], json!(items));
    sqlx::query("DELETE FROM upstream_account_data WHERE account_id IN (SELECT id FROM upstream_accounts WHERE name='zeta')").execute(&db).await.unwrap();
    assert_eq!(api(&app, "GET", &path, None, admin).await.0, 503);
}

#[tokio::test]
async fn proxy_stats_count_only_direct_current_accounts_and_preserve_unknown_metrics() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let admin = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let missing = format!("{LIST}/{}/stats", uuid::Uuid::now_v7());
    for (token, code) in [(None, 401), (b["access_token"].as_str(), 403), (admin, 423)] {
        assert_eq!(api(&app, "GET", &missing, None, token).await.0, code);
    }
    admin_compliance::acknowledge_fixture(&app, admin).await;
    let (status, body) = api(&app, "GET", &missing, None, admin).await;
    assert_eq!(status, 404);
    assert_eq!(body["reason"], "PROXY_NOT_FOUND");
    assert_eq!(
        api(&app, "GET", "admin/proxies/bad/stats", None, admin)
            .await
            .0,
        400
    );

    let accounts = ["ok","disabled","archived","other"].map(|name| {
        json!({"name":name,"platform":"anthropic","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7().to_string()},
               "proxy_key":if name=="other" {"http|other.invalid|80||"} else {"http|primary.invalid|80||"}})
    });
    let data = json!({"data":{"proxies":[
        {"name":"same","protocol":"http","host":"primary.invalid","port":80},
        {"name":"same","protocol":"http","host":"other.invalid","port":80},
        {"name":"empty","protocol":"http","host":"empty.invalid","port":80}],"accounts":accounts}});
    let imported = api(&app, "POST", "admin/accounts/data", Some(data), admin).await;
    assert_eq!(imported.1["data"]["account_created"], 4);
    sqlx::query("UPDATE upstream_accounts SET deleted_at=CURRENT_TIMESTAMP WHERE name='archived'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET status='error' WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='disabled')")
        .execute(&db).await.unwrap();
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='ok')")
        .execute(&db).await.unwrap();
    for (host, total, active) in [
        ("empty.invalid", 0, 0),
        ("other.invalid", 1, 1),
        ("primary.invalid", 2, 1),
    ] {
        let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE host=?")
            .bind(host)
            .fetch_one(&db)
            .await
            .unwrap();
        let (code, body) = api(&app, "GET", &format!("{LIST}/{id}/stats"), None, admin).await;
        assert_eq!(code, 200);
        assert_eq!(
            body["data"],
            json!({"total_accounts":total,"active_accounts":active,
            "total_requests":null,"success_rate":null,"average_latency":null})
        );
    }
    sqlx::query("DELETE FROM upstream_account_data WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='ok')")
        .execute(&db).await.unwrap();
    let id: String =
        sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE host='primary.invalid'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        api(&app, "GET", &format!("{LIST}/{id}/stats"), None, admin)
            .await
            .0,
        503
    );
}
