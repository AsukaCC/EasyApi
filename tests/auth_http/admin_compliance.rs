use super::*;

const STATUS: &str = "admin/compliance";
const ACCEPT: &str = "admin/compliance/accept";
const EN: &str = "I have read, understood, and agree to the EasySub2api Deployment and Operation Compliance Commitment";
const ZH: &str = "我已阅读、理解并同意 EasySub2api 部署与运营合规承诺";

pub(super) async fn acknowledge_fixture(app: &Router, jwt: Option<&str>) {
    let (code, body) = api(app, "POST", ACCEPT, Some(json!({"phrase":EN})), jwt).await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["required"], false);
}

#[tokio::test]
async fn receipt_uses_current_forwarding_settings_and_trusted_proxy_chain() {
    let (_dir, app, db) = fixture().await;
    let app = app.layer(axum::Extension(
        "10.0.0.0/8".parse::<easyapi::TrustedProxies>().unwrap(),
    ));
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str().unwrap();
    let (status, _) = api(
        &app,
        "PUT",
        "admin/settings",
        Some(json!({
            "api_key_acl_trust_forwarded_ip":true,
            "forwarded_client_ip_headers":["X-Test-Cdn"]
        })),
        Some(token),
    )
    .await;
    assert_eq!(status, 200);
    for expected in ["203.0.113.7", "198.51.100.4"] {
        let pool = db.clone();
        let body = Body::from_stream(futures_util::stream::once(async move {
            sqlx::query("UPDATE forwarded_ip_settings SET value='false' WHERE name='api_key_acl_trust_forwarded_ip'")
                .execute(&pool).await.unwrap();
            Ok::<_, std::io::Error>(axum::body::Bytes::from(json!({"phrase":EN}).to_string()))
        }));
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/admin/compliance/accept")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .header("x-test-cdn", "invalid, 10.0.0.4")
            .header("x-test-cdn", "203.0.113.7")
            .header("x-forwarded-for", "198.51.100.4, 10.0.0.3")
            .extension(axum::extract::ConnectInfo(
                "10.0.0.2:80".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(body)
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let data: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(data["data"]["acknowledgement"]["ip_address"], expected);
        let (_, saved) = api(&app, "GET", STATUS, None, Some(token)).await;
        assert_eq!(saved["data"]["acknowledgement"]["ip_address"], expected);
    }
}

#[tokio::test]
async fn receipt_records_connection_peer_and_survives_new_session_without_renewal() {
    let (_dir, app, db) = fixture().await;
    let session = login_only(&app, "a").await;
    let jwt = session["access_token"].as_str().unwrap();
    let peer: std::net::SocketAddr = "192.0.2.10:4433".parse().unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/admin/compliance/accept")
        .header("authorization", format!("Bearer {jwt}"))
        .header("content-type", "application/json")
        .header("user-agent", "fixture-browser")
        .header("x-forwarded-for", "198.51.100.20")
        .extension(axum::extract::ConnectInfo(peer))
        .body(Body::from(json!({"phrase":EN}).to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let data: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 8192).await.unwrap()).unwrap();
    let ack = &data["data"]["acknowledgement"];
    assert_eq!(ack["ip_address"], "192.0.2.10");
    assert_eq!(ack["user_agent"], "fixture-browser");
    let next = login_only(&app, "a").await;
    let jwt = next["access_token"].as_str();
    assert_eq!(
        api(&app, "GET", STATUS, None, jwt).await.1["data"]["acknowledgement"],
        *ack
    );
    assert_eq!(
        api(
            &app,
            "POST",
            ACCEPT,
            Some(json!({"phrase":"incorrect"})),
            jwt
        )
        .await
        .0,
        400
    );
    assert_eq!(
        api(&app, "GET", STATUS, None, jwt).await.1["data"]["acknowledgement"],
        *ack
    );
    sqlx::query(
        "UPDATE admin_compliance_receipts SET document_en='unrelated' WHERE admin_user_id='a'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        api(&app, "GET", "admin/payment/orders", None, jwt).await.0,
        423
    );
    acknowledge_fixture(&app, jwt).await;
    let renewed = api(&app, "GET", STATUS, None, jwt).await.1;
    for k in ["ip_address", "user_agent"] {
        assert!(renewed["data"]["acknowledgement"].get(k).is_none());
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM admin_compliance_receipts")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn per_admin_gate_covers_payment_and_writes_but_not_user_routes() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let b = login_only(&app, "b").await;
    let (admin, other) = (a["access_token"].as_str(), b["access_token"].as_str());
    for (jwt, expected) in [(None, 401), (other, 403)] {
        for (verb, path, data) in [
            ("GET", STATUS, None),
            ("POST", ACCEPT, Some(json!({"phrase":EN}))),
            ("GET", "admin/users", None),
        ] {
            assert_eq!(api(&app, verb, path, data, jwt).await.0, expected);
        }
    }
    let (code, status) = api(&app, "GET", STATUS, None, admin).await;
    assert_eq!(code, 200);
    let status = &status["data"];
    assert_eq!(status["version"], "v2026.06.10");
    assert_eq!(status["required"], true);
    assert!(status.get("acknowledgement").is_none());
    assert_eq!(
        (
            status["ack_phrase_en"].as_str(),
            status["ack_phrase_zh"].as_str()
        ),
        (Some(EN), Some(ZH))
    );
    for (verb, path, data) in [
        (
            "PUT",
            "admin/settings",
            Some(json!({"backend_mode_enabled":true})),
        ),
        ("GET", "admin/payment/orders", None),
        ("GET", "admin/accounts/data", None),
    ] {
        let (code, body) = api(&app, verb, path, data, admin).await;
        assert_eq!(code, 423);
        assert_eq!(body["code"], "ADMIN_COMPLIANCE_ACK_REQUIRED");
        for k in [
            "version",
            "document_path_zh",
            "document_path_en",
            "document_url_zh",
            "document_url_en",
        ] {
            assert_eq!(body["metadata"][k], status[k]);
        }
    }
    assert_eq!(request(&app, "me", None, other).await.0, 200);
    assert_eq!(
        api(&app, "GET", "settings/public", None, None).await.1["data"]["backend_mode_enabled"],
        false
    );
    let wrong = api(
        &app,
        "POST",
        ACCEPT,
        Some(json!({"phrase":EN,"language":"zh-CN"})),
        admin,
    )
    .await;
    assert_eq!(
        (wrong.0, wrong.1["reason"].as_str()),
        (400, Some("ADMIN_COMPLIANCE_INVALID_PHRASE"))
    );
    assert_eq!(api(&app, "GET", "admin/settings", None, admin).await.0, 423);
    let ok = api(
        &app,
        "POST",
        ACCEPT,
        Some(json!({"phrase":format!("  {ZH}\n"),"language":" ZH-cn ","admin_user_id":"b"})),
        admin,
    )
    .await;
    assert_eq!(ok.0, 200);
    let ack = &ok.1["data"]["acknowledgement"];
    assert_eq!(ack["admin_user_id"], "a");
    assert_eq!(ack["version"], status["version"]);
    assert_eq!(ack["document_en"], status["document_path_en"]);
    assert_eq!(ack["document_zh"], status["document_path_zh"]);
    chrono::DateTime::parse_from_rfc3339(ack["accepted_at"].as_str().unwrap()).unwrap();
    assert_eq!(api(&app, "GET", "admin/settings", None, admin).await.0, 200);
    sqlx::query("UPDATE users SET role='admin' WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let b = login_only(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/settings",
            None,
            b["access_token"].as_str()
        )
        .await
        .0,
        423
    );
    sqlx::query("UPDATE admin_compliance_receipts SET version='older' WHERE admin_user_id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", STATUS, None, admin).await.1["data"]["required"],
        true
    );
    assert_eq!(api(&app, "GET", "admin/settings", None, admin).await.0, 423);
    acknowledge_fixture(&app, admin).await;
    assert_eq!(
        request(&app, "revoke-all-sessions", None, admin).await.0,
        200
    );
    assert_eq!(api(&app, "GET", STATUS, None, admin).await.0, 401);
    assert_eq!(api(&app, "GET", "admin/settings", None, admin).await.0, 401);
}
