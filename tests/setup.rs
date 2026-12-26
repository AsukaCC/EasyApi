use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(app: Router, method: &str, uri: &str, body: Value) -> (u16, Value) {
    let response = app
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status().as_u16();
    (
        status,
        serde_json::from_slice(&to_bytes(response.into_body(), 16384).await.unwrap()).unwrap(),
    )
}

#[tokio::test]
async fn one_install_wins_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sqlite");
    let app = easyapi::router(easyapi::Store::open(&path).await.unwrap());
    assert_eq!(
        call(app.clone(), "GET", "/health", Value::Null).await,
        (200, json!({"status":"ok"}))
    );
    assert_eq!(
        call(app.clone(), "GET", "/setup/status", Value::Null)
            .await
            .1["data"],
        json!({"needs_setup":true,"step":"welcome"})
    );
    let input = json!({"admin":{"email":"admin@example.test","password":"dummy-setup-password"}});
    let (a, b) = tokio::join!(
        call(app.clone(), "POST", "/setup/install", input.clone()),
        call(app.clone(), "POST", "/setup/install", input.clone())
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [200, 403]);
    drop(app);
    let reopened = easyapi::router(easyapi::Store::open(&path).await.unwrap());
    assert_eq!(
        call(reopened.clone(), "GET", "/setup/status", Value::Null).await,
        (
            200,
            json!({"code":0,"data":{"needs_setup":false,"step":"completed"}})
        )
    );
    assert_eq!(
        call(reopened.clone(), "POST", "/setup/install", input)
            .await
            .0,
        403
    );
    #[cfg(feature = "setup-diagnostics")]
    for uri in ["/setup/test-db", "/setup/test-redis"] {
        assert_eq!(
            call(reopened.clone(), "POST", uri, Value::Null).await.0,
            403
        );
    }
    assert_eq!(
        call(reopened, "POST", "/setup/install", json!({})).await.0,
        403
    );
}

#[tokio::test]
async fn invalid_payload_never_closes_setup() {
    let dir = tempfile::tempdir().unwrap();
    let app = easyapi::router(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
    );
    for (email, password) in [
        ("bad", "dummy-password"),
        ("a@b", "dummy-password"),
        ("User <u@example.test>", "dummy-password"),
        ("u@example.test", "short"),
        ("u@example.test", &"a".repeat(10)),
        ("u@example.test", "一二三四五六7"),
        ("u@example.test", &"a".repeat(73)),
    ] {
        let (status, body) = call(
            app.clone(),
            "POST",
            "/setup/install",
            json!({"admin":{"email":email,"password":password}}),
        )
        .await;
        assert_eq!(status, 400);
        assert_eq!(body["code"], 400);
        assert!(!body.to_string().contains(password));
    }
    assert_eq!(
        call(app, "GET", "/setup/status", Value::Null).await.1["data"]["needs_setup"],
        true
    );
}
