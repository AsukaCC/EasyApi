use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use tower::ServiceExt;

#[tokio::test]
async fn legacy_links_verify_after_reopen_and_only_disable_the_signed_event() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open(&path).await.unwrap();
    let secret = uuid::Uuid::now_v7().to_string();
    let mut db = store.0.acquire().await.unwrap();
    store
        .import_unsubscribe_secret(&mut db, &secret)
        .await
        .unwrap();
    store
        .import_unsubscribe_secret(&mut db, &secret)
        .await
        .unwrap();
    assert!(
        store
            .import_unsubscribe_secret(&mut db, "different synthetic value")
            .await
            .is_err()
    );
    drop(db);
    drop(store);
    let store = Store::open(&path).await.unwrap();
    let app = crate::settings::router(store.clone());
    let token = |event: &str, exp: i64| {
        let raw = serde_json::json!({"email":"member<&@example.test","event":event,"exp":exp});
        let payload = URL_SAFE_NO_PAD.encode(raw.to_string());
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(payload.as_bytes());
        format!(
            "{payload}.{}",
            URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
        )
    };
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let valid = token(" Subscription.Expiry_Reminder ", now + 3600);
    for (input, status) in [
        (String::new(), 400),
        (valid.clone() + "x", 400),
        (token("balance.low", now - 1), 400),
        (token("account.quota_alert", now + 3600), 400),
        (valid.clone(), 200),
        (valid, 200),
    ] {
        let req = Request::builder()
            .uri(format!("/api/v1/settings/email-unsubscribe?token={input}"))
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), status);
        if status == 200 {
            assert_eq!(res.headers()["content-type"], "text/html; charset=utf-8");
            let html = to_bytes(res.into_body(), 8192).await.unwrap();
            assert!(
                std::str::from_utf8(&html)
                    .unwrap()
                    .contains("member&lt;&amp;@example.test")
            );
        } else {
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM notification_email_history")
                .fetch_one(&store.0)
                .await
                .unwrap();
            assert_eq!(count, 0);
        }
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM notification_email_history")
            .fetch_all(&store.0)
            .await
            .unwrap();
    assert_eq!(
        rows,
        [(
            preference_key("subscription.expiry_reminder", "member<&@example.test"),
            "unsubscribed".into()
        )]
    );
}
