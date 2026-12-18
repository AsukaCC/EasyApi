//! Historical bindings may be inspected and reconciled, but never dispatched.
use super::*;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Error, client::IntoClientRequest},
};
const GROUP: &str = "00000000-0000-7000-8000-000000000001";

struct Archive {
    _dir: tempfile::TempDir,
    app: Router,
    db: sqlx::SqlitePool,
    key: String,
    provider: TcpListener,
    platform: String,
    account: String,
    envelope: Vec<u8>,
}
impl Archive {
    async fn new(platform: &str) -> Self {
        let (dir, _, db) = native_fixture().await;
        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", provider.local_addr().unwrap());
        let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let app = easyapi::router_with_transports(
            store,
            chrono_tz::UTC,
            Some(&origin),
            "0.000001",
            true,
            easyapi::OpenAiWsConfig::new(true, 1, Some(&origin))
                .unwrap()
                .with_paid_text(true),
        )
        .unwrap();
        let member = login(&app, "b").await;
        let admin = login(&app, "a").await;
        let (status, response) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":"historical","group_id":GROUP,"quota":10,"rate_limit_5h":2})),
            member["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let key = response["data"]["key"].as_str().unwrap().to_owned();
        let (status, acct) = api(
            &app,
            "POST",
            "admin/accounts",
            Some(json!({
                "name": "loopback", "type": "apikey", "platform": "openai",
                "group_ids": [GROUP], "concurrency": 2,
                "credentials": {"base_url": origin, "api_key": uuid::Uuid::new_v4()}
            })),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        let account = acct["data"]["id"].as_str().unwrap().to_owned();
        let envelope =
            sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                .bind(&account)
                .fetch_one(&db)
                .await
                .unwrap();
        sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
            .execute(&db)
            .await
            .unwrap();
        // Check the same key before retiring its group. Keep a real, eligible
        // OpenAI target bound to the group so accidental fallback is observable.
        let req = Request::get("/v1/models")
            .header("x-api-key", &key)
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 200);
        if platform == "composite" {
            composite_routes::archive(&db).await;
        } else {
            sqlx::query("UPDATE groups SET platform=? WHERE id=?")
                .bind(platform)
                .bind(GROUP)
                .execute(&db)
                .await
                .unwrap();
        }
        Self {
            _dir: dir,
            app,
            db,
            key,
            provider,
            platform: platform.into(),
            account,
            envelope,
        }
    }
    async fn check(&self, method: &str, path: &str, body: &Value, status: u16) {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("x-api-key", &self.key)
            .header("content-type", "application/json");
        if method == "POST" {
            req = req.header("idempotency-key", "replay");
        }
        let req = req
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let res = tokio::time::timeout(Duration::from_secs(4), self.app.clone().oneshot(req))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(res.status(), status, "{method} {path}");
        let bytes = to_bytes(res.into_body(), 16384).await.unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(&self.key));
        if status == 404 {
            assert!(bytes.is_empty());
        }
    }
    async fn preserved(self) {
        let db = &self.db;
        let snapshot: (String, String, String, String, i64, i64, i64) = sqlx::query_as(
            "SELECT g.platform, k.quota_used, k.usage_5h, w.recharge_balance,
                    (SELECT count(*) FROM message_calls),
                    (SELECT count(*) FROM wallet_usage_debits),
                    (SELECT count(*) FROM managed_groups WHERE id = g.id)
             FROM personal_keys k
             JOIN groups g ON k.group_id = g.id
             JOIN wallet_balances w ON k.user_id = w.user_id
             JOIN upstream_account_groups j ON g.id = j.group_id
             WHERE k.user_id = 'b' AND g.id = ? AND j.account_id = ?
               AND k.status = 'active' AND g.deleted_at IS NULL",
        )
        .bind(GROUP)
        .bind(&self.account)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            snapshot,
            (
                self.platform.clone(),
                "0".into(),
                "0".into(),
                "1.00000000".into(),
                0,
                0,
                0
            )
        );
        if self.platform == "composite" {
            composite_routes::assert_preserved(db).await;
        }
        let after: Vec<u8> =
            sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                .bind(&self.account)
                .fetch_one(db)
                .await
                .unwrap();
        assert!(self.envelope == after);
        assert!(
            tokio::time::timeout(Duration::from_millis(30), self.provider.accept())
                .await
                .is_err()
        );
    }
}

pub(super) async fn denied(platform: &str, path: &str, body: Value) {
    let f = Archive::new(platform).await;
    f.check(
        if body.is_null() { "GET" } else { "POST" },
        path,
        &body,
        403,
    )
    .await;
    if !body.is_null() {
        f.check("POST", path, &body, 403).await;
    }
    f.preserved().await;
}
pub(super) async fn removed(method: &str, paths: &[&str]) {
    let f = Archive::new("grok").await;
    for path in paths {
        f.check(method, path, &json!({"model":"historical"}), 404)
            .await;
    }
    f.preserved().await;
}
pub(super) async fn socket(platform: &str, path: &str) {
    let f = Archive::new(platform).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}{path}", listener.local_addr().unwrap());
    let app = f.app.clone();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("x-api-key", f.key.parse().unwrap());
    let result = tokio::time::timeout(Duration::from_secs(4), connect_async(request))
        .await
        .unwrap();
    server.abort();
    let Err(Error::Http(res)) = result else {
        panic!("expected an HTTP handshake rejection")
    };
    assert_eq!(res.status(), 403);
    f.preserved().await;
}
