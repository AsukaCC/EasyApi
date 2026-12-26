use super::*;

const ROUTE: &str = "admin/accounts/data";
fn synthetic() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[tokio::test]
async fn backup_chains_survive_a_single_pass_import() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let mut proxies = Vec::new();
    let mut accounts = Vec::new();
    for name in ["sample-a", "sample-b", "sample-c"] {
        proxies.push(json!({"name":name,"proxy_key":name,"protocol":"http","host":format!("{name}.invalid"),"port":8080}));
        accounts.push(json!({"name":name,"type":"apikey","platform":"anthropic","proxy_key":name,"credentials":{"api_key":synthetic()}}));
    }
    let res = api(
        &app,
        "POST",
        ROUTE,
        Some(json!({"data":{"proxies":proxies,"accounts":accounts}})),
        jwt,
    )
    .await;
    assert_eq!(res.1["data"]["account_created"], 3);
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id,name FROM upstream_proxies ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    // Model an admin reassigning backups after creation, in reverse UUID order.
    for pair in rows.windows(2) {
        sqlx::query(
            "UPDATE upstream_proxies SET fallback_mode='proxy',backup_proxy_id=? WHERE id=?",
        )
        .bind(&pair[1].0)
        .bind(&pair[0].0)
        .execute(&db)
        .await
        .unwrap();
    }
    let get = api(&app, "GET", ROUTE, None, jwt).await;
    assert_eq!(get.0, 200);
    let pack = &get.1["data"];
    let names = |data: &Value| -> Vec<String> {
        data["proxies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        names(pack),
        rows.iter()
            .rev()
            .map(|(_, n)| n.clone())
            .collect::<Vec<_>>()
    );
    let (_dir2, dest, _db2) = fixture().await;
    let a2 = login(&dest, "a").await;
    let jwt2 = a2["access_token"].as_str();
    let receipt = api(&dest, "POST", ROUTE, Some(json!({"data":pack})), jwt2)
        .await
        .1;
    assert_eq!(receipt["data"]["proxy_created"], 3);
    assert_eq!(receipt["data"]["account_created"], 3);
    assert!(receipt["data"].get("errors").is_none());
    let restored = api(&dest, "GET", ROUTE, None, jwt2).await.1;
    assert!(restored["data"]["proxies"] == pack["proxies"]);
}

#[tokio::test]
async fn failures_never_return_partial_backups() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let vars = json!({"data":{"accounts":[{"name":"fixture","platform":"anthropic","type":"apikey","credentials":{"api_key":synthetic()}}],"proxies":[]}});
    assert_eq!(
        api(&app, "POST", ROUTE, Some(vars), jwt).await.1["data"]["account_created"],
        1
    );
    sqlx::query("UPDATE upstream_account_data SET envelope=zeroblob(length(envelope))")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "GET", ROUTE, None, jwt).await;
    assert_eq!(s, 403);
    assert_eq!(v["code"], "STEP_UP_TOTP_NOT_ENABLED");
    assert!(v.get("data").is_none());
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "GET", ROUTE, None, jwt).await;
    assert_eq!(s, 503);
    assert!(v.get("data").is_none());
    sqlx::query("DELETE FROM panel_settings")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", &format!("{ROUTE}?search=nomatch"), None, jwt)
            .await
            .0,
        503
    );
}

#[tokio::test]
async fn export_covers_later_pages_and_rejects_oversized_bundle() {
    let (_dir, app, _db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str().unwrap();
    let seed = json!({"name":"sample","type":"apikey","platform":"anthropic","credentials":{"api_key":synthetic()}});
    let bulk = json!({"data":{"accounts":vec![&seed;1001],"proxies":[]}});
    assert_eq!(
        api(&app, "POST", ROUTE, Some(bulk), Some(jwt)).await.1["data"]["account_created"],
        1001
    );
    let req = Request::get(format!("/api/v1/{ROUTE}?page_size=1"))
        .header("authorization", format!("Bearer {jwt}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let v: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
    assert_eq!(v["data"]["accounts"].as_array().unwrap().len(), 1001);
    // Two individually importable backups can exceed the limit when exported together.
    for label in ["large-A", "large-B"] {
        let mut row = seed.clone();
        row["name"] = label.into();
        row["credentials"]["api_key"] = synthetic().into();
        row["extra"] = json!({"sample":"X".repeat(4*1024*1024)});
        assert_eq!(
            api(
                &app,
                "POST",
                ROUTE,
                Some(json!({"data":{"accounts":[row],"proxies":[]}})),
                Some(jwt)
            )
            .await
            .1["data"]["account_created"],
            1
        );
    }
    let (s, v) = api(
        &app,
        "GET",
        &format!("{ROUTE}?search=large"),
        None,
        Some(jwt),
    )
    .await;
    assert_eq!(s, 413);
    assert!(v.get("data").is_none());
}

#[tokio::test]
async fn selected_filtered_and_independent_roundtrip() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let b = login(&app, "b").await;
    assert_eq!(api(&app, "GET", ROUTE, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", ROUTE, None, b["access_token"].as_str())
            .await
            .0,
        403
    );
    let proxy_pass = synthetic();
    let opaque = synthetic();
    let key = synthetic();
    let row = json!({"name":"Keep A","type":"apikey","platform":"anthropic","proxy_key":"alias","credentials":{"api_key":key,"custom":{"nested":[opaque,true]},"cookie":synthetic()},"extra":{"custom":{"enabled":true}},"rate_multiplier":3.4321,"notes":" sample ","auto_pause_on_expired":false,"expires_at":1900000000,"concurrency":2,"priority":3});
    let mut second = row.clone();
    second["name"] = "Keep B".into();
    second["credentials"]["api_key"] = synthetic().into();
    let mut third = second.clone();
    third["name"] = "Unselected".into();
    third["proxy_key"] = "other".into();
    let p = json!({"protocol":"socks5","host":"fixture.invalid","port":1080,"name":"proxy","password":proxy_pass,"proxy_key":"alias","expiry_warn_days":3,"expires_at":1900003000});
    let mut other = p.clone();
    other["host"] = "other.invalid".into();
    other["proxy_key"] = "other".into();
    let pack = json!({"data":{"accounts":[third,second,row],"proxies":[p,other]}});
    assert_eq!(
        api(&app, "POST", ROUTE, Some(pack), jwt).await.1["data"]["account_created"],
        3
    );
    let (s, v) = api(
        &app,
        "GET",
        &format!("{ROUTE}?group=ungrouped&search=Keep&sort_by=name&sort_order=desc&page_size=1"),
        None,
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    let data = &v["data"];
    assert_eq!(data["accounts"].as_array().unwrap().len(), 2);
    assert_eq!(data["proxies"].as_array().unwrap().len(), 1);
    assert!(data.get("type").is_none() && data.get("version").is_none());
    assert!(chrono::DateTime::parse_from_rfc3339(data["exported_at"].as_str().unwrap()).is_ok());
    assert_eq!(data["accounts"][0]["name"], "Keep B");
    let first = &data["accounts"][1];
    let proxy = &data["proxies"][0];
    assert!(
        first["credentials"]["api_key"] == key
            && first["credentials"]["custom"]["nested"][0] == opaque
    );
    assert!(first["credentials"].get("cookie").is_none());
    assert!(
        proxy["password"] == proxy_pass
            && first["proxy_key"] == format!("socks5|fixture.invalid|1080||{proxy_pass}")
            && first["proxy_key"] == proxy["proxy_key"]
    );
    assert_eq!(first["notes"], "sample");
    assert_eq!(first["rate_multiplier"].to_string(), "3.4321");
    assert_eq!(first["extra"]["custom"]["enabled"], true);
    let page = api(&app, "GET", "admin/accounts", None, jwt).await.1;
    assert_eq!(page["data"]["items"], json!([]));
    // Archived identities are available to backup only, never to runtime listing.
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM upstream_accounts WHERE name IN ('Keep A','Keep B') ORDER BY name",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(ids.len(), 2);
    let id = |i: usize| &ids[i];
    let path = format!(
        "{ROUTE}?ids={},{}&ids={}&search=Never&privacy_mode=Never&include_proxies=no",
        id(1),
        id(0),
        id(1)
    );
    let (s, v) = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(s, 200);
    let rows = v["data"]["accounts"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "Keep B");
    assert_eq!(rows[1]["name"], "Keep A");
    assert!(
        rows.iter().all(|a| a.get("proxy_key").is_none()) && !v.to_string().contains(&proxy_pass)
    );
    assert_eq!(v["data"]["proxies"], json!([]));
    for bad in [
        "ids=invalid",
        "ids=,",
        "ids%5B%5D=invalid",
        "include_proxies=maybe",
    ] {
        assert_eq!(
            api(&app, "GET", &format!("{ROUTE}?{bad}"), None, jwt)
                .await
                .0,
            400
        );
    }
    let (status, empty) = api(
        &app,
        "GET",
        &format!("{ROUTE}?privacy_mode=opaque"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(empty["data"]["accounts"], json!([]));
    assert_eq!(empty["data"]["proxies"], json!([]));
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{ROUTE}?ids={}", synthetic()),
            None,
            jwt
        )
        .await
        .1["data"]["accounts"],
        json!([])
    );
    let (_dir2, dest, _db2) = fixture().await;
    let a2 = login(&dest, "a").await;
    let jwt2 = a2["access_token"].as_str();
    let receipt = api(&dest, "POST", ROUTE, Some(json!({"data":data})), jwt2)
        .await
        .1;
    assert_eq!(receipt["data"]["account_created"], 2);
    assert_eq!(receipt["data"]["proxy_created"], 1);
    let restored = api(
        &dest,
        "GET",
        &format!("{ROUTE}?sort_by=name&sort_order=desc"),
        None,
        jwt2,
    )
    .await
    .1;
    // The retired protection policy must not be synthesized on either instance.
    for row in restored["data"]["accounts"].as_array().unwrap() {
        assert!(row["extra"].get("anti_degrade").is_none());
    }
    assert!(restored["data"]["accounts"] == data["accounts"]);
    assert!(restored["data"]["proxies"] == data["proxies"]);
}

#[tokio::test]
async fn backup_omits_live_shadows_and_their_proxy_before_the_parent_is_deleted() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let token = a["access_token"].as_str().unwrap();
    let ids = account_batch_reset::seed(&app, token, &["parent", "shadow"]).await;
    let proxy = api(
        &app,
        "POST",
        "admin/proxies",
        Some(json!({"name":"shadow proxy","protocol":"http","host":"127.0.0.1","port":1})),
        Some(token),
    )
    .await;
    assert_eq!(proxy.0, 200);
    sqlx::query("UPDATE upstream_accounts SET parent_account_id=?,quota_dimension='spark',proxy_id=? WHERE id=?")
        .bind(&ids[0]).bind(proxy.1["data"]["id"].as_str().unwrap()).bind(&ids[1]).execute(&db).await.unwrap();
    let export =
        async |query: &str| api(&app, "GET", &format!("{ROUTE}?{query}"), None, Some(token)).await;
    for query in [format!("ids={}", ids[1]), "search=shadow".into()] {
        let (code, body) = export(&query).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["accounts"].as_array().unwrap().len(), 0);
        assert_eq!(body["data"]["proxies"].as_array().unwrap().len(), 0);
        assert_eq!(body["data"]["skipped_shadows"], 1);
    }
    // Shadows are skipped even when they have no decryptable credentials of their own.
    sqlx::query("UPDATE upstream_account_data SET envelope=zeroblob(64) WHERE account_id=?")
        .bind(&ids[1])
        .execute(&db)
        .await
        .unwrap();
    for format in ["original", "config"] {
        let (code, body) = api(
            &app,
            "POST",
            "admin/accounts/data/export",
            Some(json!({"format":format,"account_ids":[ids[1]]})),
            Some(token),
        )
        .await;
        assert_eq!(code, 200);
        if format == "config" {
            assert_eq!(body["data"]["skipped_shadows"], 1);
            assert!(body["data"]["accounts"].as_array().unwrap().is_empty());
        } else {
            assert_eq!(body["data"]["skipped"], 1);
            assert!(body["data"]["text"] == "");
        }
    }
    let (code, body) = export("").await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"]["accounts"][0]["name"], "parent");
    assert_eq!(body["data"]["skipped_shadows"], 1);
    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("admin/accounts/{}", ids[0]),
            None,
            Some(token)
        )
        .await
        .0,
        200
    );
    let (code, body) = export("").await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["accounts"].as_array().unwrap().len(), 0);
    assert!(body["data"].get("skipped_shadows").is_none());
}
