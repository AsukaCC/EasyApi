use super::*;
#[tokio::test]
async fn retired_browser_flow_issues_no_sessions() {
    let (_dir, app, db) = fixture().await;
    let routes = accounts::RetiredRoutes::new(&app).await;
    routes
        .check("GET", "admin/grok/oauth/capabilities", None)
        .await;
    for action in [
        "auth-url",
        "exchange-code",
        "refresh-token",
        "sso-token",
        "create-from-oauth",
        "password",
    ] {
        routes
            .check(
                "POST",
                &format!("admin/grok/oauth/{action}"),
                Some(json!({"code":uuid::Uuid::now_v7(),"state":uuid::Uuid::now_v7()})),
            )
            .await;
    }
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT (SELECT count(*) FROM grok_oauth_sessions)+(SELECT count(*) FROM upstream_accounts)").fetch_one(&db).await.unwrap(),0);
}
#[tokio::test]
async fn retired_reconciliation_preserves_credential_and_tier() {
    let (_dir, app, db) = fixture().await;
    let routes = accounts::RetiredRoutes::new(&app).await;
    let jwt = Some(routes.admin.as_str());
    let credentials = json!({"access_token":uuid::Uuid::now_v7(),"subscription_tier":"legacy"});
    let id = accounts::archive_row(
        &app,
        &db,
        jwt,
        json!({"name":"archived","type":"oauth","platform":"grok","credentials":credentials}),
    )
    .await;
    for action in ["oauth/reconcile", "sso-to-oauth"] {
        routes
            .check(
                "POST",
                &format!("admin/grok/{action}"),
                Some(json!({"account_ids":[id],"dry_run":false})),
            )
            .await;
    }
    let (_, file) = api(
        &app,
        "GET",
        &format!("admin/accounts/data?ids={id}"),
        None,
        jwt,
    )
    .await;
    assert!(file["data"]["accounts"][0]["credentials"] == credentials);
}
