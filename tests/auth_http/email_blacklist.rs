use super::*;

#[tokio::test]
async fn admin_reviews_inbox_matches_then_disables_only_selected_users() {
    let admin = uuid::Uuid::now_v7().to_string();
    let user = uuid::Uuid::now_v7().to_string();
    let (_dir, app, db) = fixture_with_ids(&admin, &user).await;
    let operator = login(&app, &admin).await;
    let jwt = operator["access_token"].as_str();
    sqlx::query("UPDATE users SET email='Fi.Rst+old@googlemail.com' WHERE id=?")
        .bind(&user)
        .execute(&db)
        .await
        .unwrap();
    let (status, ordinary) = api(
        &app,
        "POST",
        "auth/login",
        Some(json!({"email":"Fi.Rst+old@googlemail.com","password":"test-password-only"})),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let member = ordinary["data"]["access_token"].as_str();
    let settings = "admin/settings/registration-email-blacklist";
    let find = "admin/users/blacklist-matches";
    let disable = "admin/users/batch-disable";
    let emails = json!({"emails":[" FIRST@gmail.com. ","first@gmail.com","x.y@example.org",""]});
    assert_eq!(api(&app, "GET", settings, None, member).await.0, 403);
    assert_eq!(
        api(
            &app,
            "POST",
            disable,
            Some(json!({"user_ids":[user]})),
            member
        )
        .await
        .0,
        403
    );
    let (status, result) = api(&app, "PUT", settings, Some(emails.clone()), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(
        result["data"]["added"],
        json!(["first@gmail.com", "x.y@example.org"])
    );
    assert_eq!(
        api(&app, "PUT", settings, Some(emails.clone()), jwt)
            .await
            .1["data"]["added"],
        json!([])
    );
    assert_eq!(
        api(&app, "PUT", settings, Some(json!({"emails":["bad"]})), jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "GET", settings, None, jwt).await.1["data"]["emails"],
        result["data"]["added"]
    );
    assert_eq!(api(&app, "GET", "auth/me", None, member).await.0, 200);
    let result = api(&app, "POST", find, Some(emails.clone()), jwt).await.1;
    assert_eq!(result["data"]["total"], 1);
    assert_eq!(result["data"]["items"][0]["id"], user);
    sqlx::query("INSERT INTO mcp_oauth_grants(id,client_id,client_name,user_id,token_version,resource,scope,created_at_us,expires_at_us) VALUES('fixture','client','Fixture',?,0,'local','user',1,2)").bind(&user).execute(&db).await.unwrap();
    let targets = json!({"user_ids":[admin,user,user,""]});
    assert_eq!(
        api(&app, "POST", disable, Some(targets.clone()), jwt)
            .await
            .1["data"]["affected"],
        1
    );
    assert_eq!(
        api(&app, "POST", disable, Some(targets), jwt).await.1["data"]["affected"],
        0
    );
    assert_eq!(
        api(&app, "POST", find, Some(emails), jwt).await.1["data"]["total"],
        0
    );
    assert_ne!(api(&app, "GET", "auth/me", None, member).await.0, 200);
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT revoked_at_us IS NOT NULL FROM mcp_oauth_grants WHERE id='fixture'"
        )
        .fetch_one(&db)
        .await
        .unwrap()
    );
}
