use super::*;
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    http::Request,
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tower::ServiceExt;

#[tokio::test]
async fn verified_corporate_callback_requires_password_before_linking_an_existing_email() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("panel.sqlite")).await.unwrap();
    let app = crate::router(store.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let denied = Arc::new(AtomicBool::new(true));
    let deny = denied.clone();
    let tokens = Arc::new(AtomicUsize::new(0));
    let issued = tokens.clone();
    let upstream=Router::new()
        .route("/v1.0/oauth2/userAccessToken",post(|Json(v):Json<Value>|async move{
            assert_eq!(v["code"],"fixture-code");
            Json(json!({"accessToken":"user-fixture"}))
        }))
        .route("/v1.0/contact/users/me",get(|h:HeaderMap|async move{
            assert_eq!(h["x-acs-dingtalk-access-token"],"user-fixture");
            Json(json!({"unionId":"fixture-union","nick":"Fixture Nick"}))
        }))
        .route("/v1.0/oauth2/accessToken",post(move |Json(v):Json<Value>|{let count=issued.clone(); async move{
            assert_eq!(v["appKey"],"fixture-app");
            count.fetch_add(1,Ordering::SeqCst);
            Json(json!({"accessToken":"corp-fixture","expireIn":7200}))
        }}))
        .route("/topapi/user/getbyunionid",post(move |uri:axum::http::Uri,Json(v):Json<Value>|{let deny=deny.clone();async move{
            assert_eq!(uri.query(),Some("access_token=corp-fixture"));assert_eq!(v["unionid"],"fixture-union");
            Json(if deny.load(Ordering::SeqCst){json!({"errcode":60121,"errmsg":"private provider text"})}else{json!({"errcode":0,"result":{"userid":"member"}})})
        }}))
        .route("/topapi/v2/user/get",post(|Json(v):Json<Value>|async move{
            assert_eq!(v["userid"],"member");Json(json!({"errcode":0,"result":{"userid":"member","name":"Staff","org_email":"member@example.test","email":"personal@example.test","dept_id_list":[1,42]}}))
        }));
    let server = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let hash = bcrypt::hash("fixture-password", 4).unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('member','member@example.test',?,'user')").bind(hash).execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO registration_settings(name,value) VALUES('registration_enabled','true') ON CONFLICT(name) DO UPDATE SET value=excluded.value").execute(&store.0).await.unwrap();
    let cfg = Authorization {
        url: base.parse().unwrap(),
        client_id: "fixture-app".into(),
        secret: zeroize::Zeroizing::new("fixture-secret".into()),
        scopes: "openid".into(),
        redirect: format!("{base}/callback"),
        token_url: format!("{base}/v1.0/oauth2/userAccessToken"),
        info_url: format!("{base}/v1.0/contact/users/me").parse().unwrap(),
        policy: "internal_only".into(),
        frontend: "/auth/dingtalk/callback".into(),
        require_email: true,
    };
    let mut h = HeaderMap::new();
    let browser = format!(
        "oauth_pending_browser_session={}",
        URL_SAFE_NO_PAD.encode("browser")
    );
    h.insert(
        header::COOKIE,
        format!(
            "dingtalk_oauth_state={}; {browser}",
            URL_SAFE_NO_PAD.encode("state")
        )
        .parse()
        .unwrap(),
    );
    let callback = |expected| finish(&store, &cfg, &h, expected, "fixture-code");
    assert!(
        callback("wrong").await.ok().unwrap().headers()["location"]
            .to_str()
            .unwrap()
            .contains("error=csrf")
    );
    let denied_url = callback("state").await.ok().unwrap().headers()["location"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(denied_url.contains("corp_rejected") && !denied_url.contains("private"));
    denied.store(false, Ordering::SeqCst);
    let cookies = |res: Response| {
        format!(
            "{}; {browser}",
            res.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
        )
    };
    let post = |path: &str, cookie: String, body: Value| {
        let req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/auth/oauth/{path}"))
            .header("content-type", "application/json")
            .header("cookie", cookie)
            .body(Body::from(body.to_string()))
            .unwrap();
        let app = app.clone();
        async move {
            let res = app.oneshot(req).await.unwrap();
            let status = res.status().as_u16();
            (
                status,
                serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 32768).await.unwrap())
                    .unwrap(),
            )
        }
    };
    let cookie = cookies(callback("state").await.ok().unwrap());
    let (status, choice) = post(
        "pending/exchange",
        cookie.clone(),
        json!({"adopt_display_name":true}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        choice["data"]["existing_account_email"],
        "member@example.test"
    );
    assert!(choice["data"].get("access_token").is_none());
    let input = json!({"email":"member@example.test","password":"fixture-password"});
    assert_ne!(
        post("oidc/bind-login", cookie.clone(), input.clone())
            .await
            .0,
        200
    );
    assert_eq!(
        post("dingtalk/bind-login", cookie.clone(), input.clone())
            .await
            .0,
        200
    );
    assert_ne!(post("dingtalk/bind-login", cookie, input).await.0, 200);
    let returning = cookies(callback("state").await.ok().unwrap());
    assert!(
        post("pending/exchange", returning, json!({})).await.1["data"]["access_token"].is_string()
    );
    assert_eq!(tokens.load(Ordering::SeqCst), 1);
    server.abort();
}
