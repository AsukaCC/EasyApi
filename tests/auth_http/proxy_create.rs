use super::*;

const PATH: &str = "admin/proxies";

async fn post(
    app: &Router,
    token: &str,
    key: &str,
    fields: &Value,
) -> (u16, axum::http::HeaderMap, Value) {
    let request = Request::post("/api/v1/admin/proxies")
        .header("authorization", format!("Bearer {token}"))
        .header("idempotency-key", key)
        .body(Body::from(fields.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let parsed =
        serde_json::from_slice(&to_bytes(body, 32 * 1024).await.unwrap()).unwrap_or(Value::Null);
    (parts.status.as_u16(), parts.headers, parsed)
}

fn input() -> Value {
    json!({"Name":" Primary ","Protocol":"http","host":"127.0.0.1","port":1,"username":null,"password":null})
}

#[tokio::test]
async fn create_validates_actor_and_preserves_two_explicit_endpoint_ids() {
    let (_dir, app, _) = fixture().await;
    let member = login(&app, "b").await;
    let session = login_only(&app, "a").await;
    let jwt = session["access_token"].as_str();
    for (token, expected) in [
        (None, 401),
        (member["access_token"].as_str(), 403),
        (jwt, 423),
    ] {
        assert_eq!(
            api(&app, "POST", PATH, Some(input()), token).await.0,
            expected
        );
    }
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    let create = |body| api(&app, "POST", PATH, Some(body), jwt);
    let (status, first) = create(input()).await;
    assert_eq!(status, 200);
    let first = &first["data"];
    assert_eq!(first["name"], "Primary");
    assert_eq!(first["expiry_warn_days"], 0);
    assert_eq!(first["fallback_mode"], "none");
    assert_eq!(first["status"], "active");
    assert!(first.get("password").is_none());
    assert!(first.get("latency_status").is_none());
    let mut fields = input();
    fields["backup_proxy_id"] = first["id"].clone();
    fields["fallback_mode"] = "proxy".into();
    fields["expires_at"] = 1900000000.into();
    let (status, second) = create(fields).await;
    assert_eq!(status, 200);
    let second = &second["data"];
    assert_ne!(second["id"], first["id"]);
    assert_eq!(second["backup_proxy_id"], first["id"]);
    assert_eq!(second["expires_at"], "2030-03-17T17:46:40Z");
    for (field, value, status) in [
        ("protocol", json!("HTTP"), 400),
        ("name", json!(" "), 500),
        ("port", json!(65536), 400),
        ("host", json!(null), 400),
        ("expiry_warn_days", json!(-1), 400),
        ("expires_at", json!(253402300800_i64), 400),
        ("fallback_mode", json!("proxy"), 400),
        ("backup_proxy_id", json!(uuid::Uuid::now_v7()), 500),
    ] {
        let mut bad = input();
        bad.as_object_mut()
            .unwrap()
            .retain(|name, _| !name.eq_ignore_ascii_case(field));
        bad[field] = value;
        assert_eq!(create(bad).await.0, status, "{field}");
    }
    assert_eq!(
        api(&app, "GET", PATH, None, jwt).await.1["data"]["total"],
        2
    );
    let original = first["id"].as_str().unwrap();
    assert_eq!(
        api(&app, "DELETE", &format!("{PATH}/{original}"), None, jwt)
            .await
            .0,
        200
    );
    let spelling = original.replace('-', "").to_uppercase();
    let mut with_archived_backup = input();
    with_archived_backup["backup_proxy_id"] = spelling.clone().into();
    with_archived_backup["fallback_mode"] = "proxy".into();
    let (status, added) = create(with_archived_backup).await;
    assert_eq!(status, 200);
    assert_eq!(added["data"]["backup_proxy_id"], spelling);
    let path = format!("{PATH}/{}", added["data"]["id"].as_str().unwrap());
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["backup_proxy_id"],
        original
    );
}

#[tokio::test]
async fn keyed_retries_are_atomic_and_return_the_original_masked_receipt() {
    let (dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str().unwrap();
    let mut fields = input();
    let password = uuid::Uuid::now_v7().to_string();
    fields["password"] = password.clone().into();
    let key = uuid::Uuid::now_v7().to_string();
    let (a, b) = tokio::join!(
        post(&app, jwt, &key, &fields),
        post(&app, jwt, &key, &fields)
    );
    assert_eq!((a.0, b.0), (200, 200));
    let (new, cached) = if a.1.contains_key("x-idempotency-replayed") {
        (b, a)
    } else {
        (a, b)
    };
    assert_eq!(cached.1["x-idempotency-replayed"], "true");
    assert!(new.2["data"]["password"] == password);
    assert_eq!(cached.2["data"]["password"], "***");
    let id = new.2["data"]["id"].as_str().unwrap();
    assert_eq!(cached.2["data"]["id"], id);
    for file in ["app.sqlite", "app.sqlite-wal"] {
        let bytes = std::fs::read(dir.path().join(file)).unwrap();
        for marker in [&key, &password] {
            assert!(
                !bytes.windows(marker.len()).any(|v| v == marker.as_bytes()),
                "unexpected plaintext in {file}"
            );
        }
    }
    let path = format!("{PATH}/{id}");
    assert_eq!(api(&app, "DELETE", &path, None, Some(jwt)).await.0, 200);
    let replay = post(&app, jwt, &key, &fields).await;
    assert_eq!(replay.2, cached.2);
    fields["port"] = 2.into();
    assert_eq!(
        post(&app, jwt, &key, &fields).await.2["reason"],
        "IDEMPOTENCY_KEY_CONFLICT"
    );
    fields["fallback_mode"] = "proxy".into();
    assert_eq!(
        post(&app, jwt, "another-key", &fields).await.2["reason"],
        "PROXY_BACKUP_REQUIRED"
    );
    let retry = post(&app, jwt, "another-key", &fields).await;
    assert_eq!(retry.2["reason"], "IDEMPOTENCY_RETRY_BACKOFF");
    assert!(retry.1.contains_key("retry-after"));
    assert_eq!(
        post(&app, jwt, "bad key", &fields).await.2["reason"],
        "IDEMPOTENCY_KEY_INVALID"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_proxies")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn create_rechecks_retry_deadlines_and_rolls_back_when_receipt_cannot_commit() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str().unwrap();
    let body = input();
    sqlx::query("CREATE TRIGGER fail_receipt BEFORE INSERT ON proxy_create_receipts BEGIN SELECT RAISE(ABORT,'injected'); END")
        .execute(&db).await.unwrap();
    let failed = post(&app, jwt, "atomic", &body).await;
    assert_eq!(failed.0, 503);
    assert_eq!(failed.2["reason"], "IDEMPOTENCY_STORE_UNAVAILABLE");
    assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT (SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM upstream_proxy_refs)").fetch_one(&db).await.unwrap(),(0,0));
    sqlx::query("DROP TRIGGER fail_receipt")
        .execute(&db)
        .await
        .unwrap();
    let (_, _, ok) = post(&app, jwt, "atomic", &body).await;
    let id = ok["data"]["id"].as_str().unwrap();
    let mut dependent = input();
    dependent["backup_proxy_id"] = id.into();
    sqlx::query("CREATE TRIGGER fail_proxy BEFORE INSERT ON upstream_proxies BEGIN SELECT RAISE(ABORT,'injected'); END").execute(&db).await.unwrap();
    assert_eq!(post(&app, jwt, "dependent", &dependent).await.0, 503);
    sqlx::query("DROP TRIGGER fail_proxy")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(post(&app, jwt, "dependent", &dependent).await.0, 409);
    sqlx::query("UPDATE proxy_create_receipts SET retry_at=1 WHERE sealed_response IS NULL")
        .execute(&db)
        .await
        .unwrap();
    let (status, _, saved) = post(&app, jwt, "dependent", &dependent).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["backup_proxy_id"], id);
    sqlx::query("UPDATE proxy_create_receipts SET expires_at=1")
        .execute(&db)
        .await
        .unwrap();
    let (status, headers, next) = post(&app, jwt, "atomic", &body).await;
    assert_eq!(status, 200);
    assert!(!headers.contains_key("x-idempotency-replayed"));
    assert_ne!(next["data"]["id"], id);
}

#[tokio::test]
async fn creation_rechecks_acknowledgement_when_the_body_finishes() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str().unwrap();
    // The middleware has admitted the session when the body starts arriving.
    let reading = db.clone();
    let body = Body::from_stream(futures_util::stream::once(async move {
        sqlx::query("DELETE FROM admin_compliance_receipts")
            .execute(&reading)
            .await
            .unwrap();
        Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(input().to_string()))
    }));
    let request = Request::post("/api/v1/admin/proxies")
        .header("authorization", format!("Bearer {jwt}"))
        .header("idempotency-key", "queued")
        .body(body)
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 423);
    assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT (SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM proxy_create_receipts)").fetch_one(&db).await.unwrap(),(0,0));
}
