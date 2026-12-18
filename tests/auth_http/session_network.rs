use super::{api, fixture, login, login_only, request};
use axum::{
    Router,
    extract::{ConnectInfo, Request},
    http::HeaderValue,
    middleware,
};
use serde_json::{Value, json};
use std::net::SocketAddr;

fn client(app: &Router, addr: &'static str, agent: &'static str) -> Router {
    let peer: SocketAddr = addr.parse().unwrap();
    app.clone().layer(middleware::map_request(
        move |mut req: Request| async move {
            req.extensions_mut().insert(ConnectInfo(peer));
            req.headers_mut()
                .insert("user-agent", HeaderValue::from_static(agent));
            req
        },
    ))
}

#[tokio::test]
async fn change_of_network_revokes_only_the_presented_session_when_enabled() {
    let (_dir, app, db) = fixture().await;
    let original = client(&app, "192.0.2.10:9090", "BrowserFixture/1");
    let new_agent = client(&app, "192.0.2.10:9091", "BrowserFixture/2");
    let new_address = client(&app, "192.0.2.11:9090", "BrowserFixture/1");
    let admin = login(&original, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login_only(&original, "b").await;
    let second = login_only(&original, "b").await;
    let token = user["access_token"].as_str();
    let read = api(&original, "GET", "admin/settings", None, jwt).await;
    assert_eq!(read.1["data"]["session_binding_enabled"], false);
    assert_eq!(request(&new_agent, "me", None, token).await.0, 200);
    for patch in [json!({"session_binding_enabled":true}), json!({})] {
        let saved = api(&original, "PUT", "admin/settings", Some(patch), jwt).await;
        assert_eq!(saved.0, 200);
        assert_eq!(saved.1["data"]["session_binding_enabled"], true);
    }
    assert_eq!(request(&original, "me", None, token).await.0, 200);
    let denied = request(&new_agent, "me", None, token).await;
    assert_eq!(denied.0, 401);
    assert_eq!(denied.1["code"], "SESSION_BINDING_MISMATCH");
    assert_eq!(request(&original, "me", None, token).await.0, 401);
    assert_eq!(
        request(&original, "me", None, second["access_token"].as_str())
            .await
            .0,
        200
    );
    let event: (String,String,String) = sqlx::query_as(
        "SELECT actor_user_id,path,client_ip FROM audit_logs WHERE action='auth.session_binding.mismatch' AND status_code=401"
    ).fetch_one(&db).await.unwrap();
    assert_eq!(
        event,
        ("b".into(), "/api/v1/auth/me".into(), "192.0.2.10".into())
    );
    let rotated = request(
        &new_address,
        "refresh",
        Some(json!({"refresh_token":second["refresh_token"]})),
        None,
    )
    .await;
    assert_eq!(rotated.0, 401);
    assert_eq!(rotated.1["reason"], "SESSION_BINDING_MISMATCH");
    assert_eq!(
        request(&original, "me", None, second["access_token"].as_str())
            .await
            .0,
        401
    );
    let denied = api(&new_address, "GET", "admin/users", None, jwt).await;
    assert_eq!(denied.0, 401);
    assert_eq!(denied.1["code"], "SESSION_BINDING_MISMATCH");
    assert_eq!(api(&original, "GET", "admin/users", None, jwt).await.0, 401);
}

#[tokio::test]
async fn refresh_adds_binding_to_an_unbound_session() {
    let (_dir, app, _db) = fixture().await;
    // No IP or User-Agent in this synthetic request gives the same missing claim as an old JWT.
    let old = login_only(&app, "b").await;
    let bound = client(&app, "192.0.2.20:3000", "BrowserFixture/1");
    let other = client(&app, "192.0.2.21:3000", "BrowserFixture/1");
    let admin = login(&bound, "a").await;
    assert_eq!(
        api(
            &bound,
            "PUT",
            "admin/settings",
            Some(json!({"session_binding_enabled":true})),
            admin["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&bound, "me", None, old["access_token"].as_str())
            .await
            .0,
        200
    );
    let rotated = request(
        &bound,
        "refresh",
        Some(json!({"refresh_token":old["refresh_token"]})),
        None,
    )
    .await;
    assert_eq!(rotated.0, 200);
    let new: &Value = &rotated.1["data"];
    assert_eq!(
        request(&bound, "me", None, new["access_token"].as_str())
            .await
            .0,
        200
    );
    let rejected = request(&other, "me", None, new["access_token"].as_str()).await;
    assert_eq!(rejected.0, 401);
    assert_eq!(rejected.1["code"], "SESSION_BINDING_MISMATCH");
}
