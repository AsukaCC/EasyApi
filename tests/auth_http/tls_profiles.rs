use super::*;

#[tokio::test]
async fn admin_edits_an_ordered_template_and_clears_an_array() {
    let (_dir, app, _db) = fixture().await;
    let user = login(&app, "b").await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/tls-fingerprint-profiles";
    assert_eq!(
        api(&app, "GET", path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status, response) = api(
        &app,
        "POST",
        path,
        Some(json!({"name":"Fixture Z","curves":[2,1,2],"description":"Note"})),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let item = format!("{path}/{}", response["data"]["id"].as_str().unwrap());
    assert_eq!(response["data"]["extensions"], json!([]));
    assert_eq!(response["data"]["enable_grease"], false);
    assert_eq!(
        api(&app, "POST", path, Some(json!({"name":"Fixture A"})), jwt)
            .await
            .0,
        200
    );
    let list = api(&app, "GET", path, None, jwt).await.1;
    assert_eq!(list["data"][0]["name"], "Fixture A");
    let patch = json!({"name":"Fixture B","curves":null,"description":null});
    let updated = api(&app, "PUT", &item, Some(patch), jwt).await.1;
    assert_eq!(updated["data"]["curves"], json!([2, 1, 2]));
    assert_eq!(updated["data"]["description"], "Note");
    assert_eq!(
        api(&app, "PUT", &item, Some(json!({"curves":[65536]})), jwt)
            .await
            .0,
        400
    );
    assert_eq!(
        api(&app, "PUT", &item, Some(json!({"curves":[]})), jwt)
            .await
            .0,
        200
    );
    assert_eq!(
        api(&app, "GET", &item, None, jwt).await.1["data"]["curves"],
        json!([])
    );
    assert_eq!(api(&app, "DELETE", &item, None, jwt).await.0, 200);
    assert_eq!(api(&app, "GET", &item, None, jwt).await.0, 404);
}
