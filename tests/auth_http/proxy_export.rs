use super::*;

const ROUTE: &str = "admin/proxies/data";

#[tokio::test]
async fn scoped_backup_preserves_filters_credentials_and_legacy_import() {
    let (_dir, app, _) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let secret = uuid::Uuid::now_v7().to_string();
    let backup = json!({"name":"Lab A","host":"backup.invalid","protocol":"http","port":80});
    let primary = json!({"name":"Lab B","host":"primary.invalid","protocol":"http","port":81,
        "username":"sample","password":secret,"backup_proxy_name":"Lab A","fallback_mode":"proxy",
        "expires_at":1900100000,"expiry_warn_days":2});
    let extra =
        json!({"name":"Étage [Lab] extra","host":"extra.invalid","protocol":"socks5","port":82});
    let inactive = json!({"name":"Lab inactive","host":"inactive.invalid","protocol":"http","port":83,"status":"inactive"});
    let seed = json!({"data":{"accounts":[],"proxies":[backup,primary,extra,inactive]}});
    assert_eq!(
        api(&app, "POST", ROUTE, Some(seed), jwt).await.1["data"]["proxy_created"],
        4
    );
    let filtered = format!(
        "{ROUTE}?protocol=http&status=active&search=%20LAB%20&sort_by=name&sort_order=asc&page=99&page_size=1&timezone=UTC"
    );
    let req = Request::get(format!("/api/v1/{filtered}"))
        .header("authorization", format!("Bearer {}", jwt.unwrap()))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let wire: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 32 * 1024).await.unwrap()).unwrap();
    let pack = &wire["data"];
    assert_eq!(pack.as_object().unwrap().len(), 3);
    assert_eq!(pack["accounts"], json!([]));
    let stamp = pack["exported_at"].as_str().unwrap();
    assert!(
        stamp.len() == 20
            && stamp.ends_with('Z')
            && chrono::DateTime::parse_from_rfc3339(stamp).is_ok()
    );
    let rows = pack["proxies"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "Lab A");
    assert!(rows[0].get("username").is_none() && rows[0].get("expiry_warn_days").is_none());
    assert_eq!(rows[1]["backup_proxy_name"], "Lab A");
    assert_eq!(rows[1]["expiry_warn_days"], 2);
    assert_eq!(rows[1]["expires_at"], 1900100000);
    assert!(
        rows[1]["password"] == secret
            && rows[1]["proxy_key"] == format!("http|primary.invalid|81|sample|{secret}")
    );

    let listed = api(&app, "GET", "admin/proxies?search=Lab%20B", None, jwt)
        .await
        .1;
    let id = listed["data"]["items"][0]["id"].as_str().unwrap();
    let missing = uuid::Uuid::now_v7();
    let query = format!(
        "{ROUTE}?ids=%20{}%20,{missing}&ids={id}&protocol=socks5",
        id.to_uppercase()
    );
    let selected = api(&app, "GET", &query, None, jwt).await.1;
    let only = selected["data"]["proxies"].as_array().unwrap();
    assert_eq!(only.len(), 1);
    assert!(only[0]["name"] == "Lab B" && only[0].get("backup_proxy_name").is_none());
    let absent = api(&app, "GET", &format!("{ROUTE}?ids={missing}"), None, jwt).await;
    assert_eq!(absent.1["data"]["proxies"], json!([]));
    // Empty ids takes the filter branch, as in the original proxy handler.
    let empty_ids = api(
        &app,
        "GET",
        &format!("{ROUTE}?ids=%20,&protocol=socks5&unused=1"),
        None,
        jwt,
    )
    .await;
    assert_eq!(empty_ids.0, 200);
    let matching = empty_ids.1["data"]["proxies"].as_array().unwrap();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0]["name"], "Étage [Lab] extra");
    let unicode = api(
        &app,
        "GET",
        &format!("{ROUTE}?search=%C3%A9tage%20%5Blab%5D"),
        None,
        jwt,
    )
    .await
    .1;
    assert_eq!(unicode["data"]["proxies"].as_array().unwrap().len(), 1);
    let (status, body) = api(
        &app,
        "GET",
        &format!("{ROUTE}?ids={id},malformed"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 400);
    assert!(body.get("data").is_none());
    let desc = api(
        &app,
        "GET",
        &filtered.replace("sort_order=asc", "sort_order=desc"),
        None,
        jwt,
    )
    .await
    .1;
    assert_eq!(desc["data"]["proxies"][0]["name"], "Lab B");

    let (_copy, dest, _) = fixture().await;
    let target = login(&dest, "a").await;
    let dest_jwt = target["access_token"].as_str();
    for (created, reused) in [(2, 0), (0, 2)] {
        let r = api(&dest, "POST", ROUTE, Some(json!({"data":pack})), dest_jwt)
            .await
            .1;
        assert_eq!(r["data"]["proxy_created"], created);
        assert_eq!(r["data"]["proxy_reused"], reused);
        assert!(r["data"].get("errors").is_none());
    }
    let restored = api(&dest, "GET", &filtered, None, dest_jwt).await.1;
    assert!(restored["data"]["proxies"] == pack["proxies"]);
}

#[tokio::test]
async fn guard_precedes_validation_and_decryption() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let b = login(&app, "b").await;
    for (token, status) in [(None, 401), (jwt, 423), (b["access_token"].as_str(), 403)] {
        assert_eq!(api(&app, "GET", ROUTE, None, token).await.0, status);
    }
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    let bundle = json!({"data":{"accounts":[],"proxies":[{"name":"broken","protocol":"http","host":"test.invalid","port":80}]}});
    assert_eq!(
        api(&app, "POST", ROUTE, Some(bundle), jwt).await.1["data"]["proxy_created"],
        1
    );
    sqlx::query("UPDATE upstream_proxies SET auth_sealed=zeroblob(length(auth_sealed))")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    let refused = api(&app, "GET", &format!("{ROUTE}?ids=invalid"), None, jwt).await;
    assert_eq!(refused.0, 403);
    assert_eq!(refused.1["code"], "STEP_UP_TOTP_NOT_ENABLED");
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    let (status, body) = api(&app, "GET", ROUTE, None, jwt).await;
    assert_eq!(status, 503);
    assert!(body.get("data").is_none());
}

#[tokio::test]
async fn oversized_proxy_backup_is_rejected_before_download() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    // Identity and ciphertext on these artificial rows cannot be used for decryption.
    sqlx::query("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10001)
      INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,status,fallback_mode,expiry_warn_days)
      SELECT printf('%036d',x),randomblob(32),'fixture','http','test.invalid',80,zeroblob(48),'active','none',0 FROM n")
        .execute(&db).await.unwrap();
    let (status, body) = api(&app, "GET", ROUTE, None, jwt).await;
    assert_eq!(status, 413);
    assert!(body.get("data").is_none());
}

#[tokio::test]
async fn exported_bytes_include_json_escaping_and_repeated_wire_credentials() {
    let (_dir, app, _db) = fixture().await;
    let a = login(&app, "a").await;
    let jwt = a["access_token"].as_str();
    let secret = format!("{}{}", uuid::Uuid::now_v7(), "\u{0001}".repeat(64));
    for batch in 0..3 {
        let rows:Vec<_>=(0..1900).map(|n| json!({"name":"sample","protocol":"http","host":format!("p{batch}-{n}.invalid"),"port":80,"username":secret,"password":secret})).collect();
        let created = api(
            &app,
            "POST",
            ROUTE,
            Some(json!({"data":{"proxies":rows,"accounts":[]}})),
            jwt,
        )
        .await;
        assert_eq!(created.1["data"]["proxy_created"], 1900);
    }
    let (status, body) = api(&app, "GET", ROUTE, None, jwt).await;
    assert_eq!(status, 413);
    assert!(body.get("data").is_none());
}
