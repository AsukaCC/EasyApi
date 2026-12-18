use super::*;

const RESOURCE: &str = "admin/user-attributes";

#[tokio::test]
async fn original_definition_lifecycle_and_omitted_fields() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let normal = login(&app, "b").await;
    let sample = json!({"key":"region","name":"Region","type":"select","options":[{"value":"east","label":"East","ignored":1}],"validation":{"pattern":"^east$","unknown":42},"required":true,"enabled":true});
    let post = |v: Value| api(&app, "POST", RESOURCE, Some(v), token);
    let unknown = format!("{RESOURCE}/{}", uuid::Uuid::now_v7());
    let reorder = format!("{RESOURCE}/reorder");
    for (m, p, body) in [
        ("POST", RESOURCE, Some(sample.clone())),
        ("PUT", &unknown, Some(json!({}))),
        ("DELETE", &unknown, None),
        ("PUT", &reorder, Some(json!({"ids":[]}))),
    ] {
        assert_eq!(api(&app, m, p, body.clone(), None).await.0, 401);
        assert_eq!(
            api(&app, m, p, body.clone(), normal["access_token"].as_str())
                .await
                .0,
            403
        );
        assert_eq!(api(&app, m, p, body, token).await.0, 503);
    }
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let (a, b) = tokio::join!(post(sample.clone()), post(sample));
    let (ok, duplicate) = if a.0 == 200 { (a, b) } else { (b, a) };
    assert_eq!(
        (duplicate.0, duplicate.1["reason"].as_str()),
        (409, Some("ATTRIBUTE_KEY_EXISTS"))
    );
    assert_eq!(ok.0, 200);
    let row = &ok.1["data"];
    let id = row["id"].as_str().unwrap();
    let path = format!("{RESOURCE}/{id}");
    assert_eq!(row["display_order"], 0);
    assert_eq!(row["validation"], json!({"pattern":"^east$"}));
    assert_eq!(row["options"], json!([{"value":"east","label":"East"}]));
    assert_eq!(
        post(json!({"key":"other","name":"Other","type":"bad"}))
            .await
            .1["reason"],
        "INVALID_ATTRIBUTE_TYPE"
    );
    assert_eq!(
        post(json!({"key":"other","name":"Other","type":"text","validation":{"pattern":"["}}))
            .await
            .1["reason"],
        "INVALID_ATTRIBUTE_PATTERN"
    );
    let get = || api(&app, "GET", RESOURCE, None, token);
    let put = |v: Value| api(&app, "PUT", &path, Some(v), token);
    assert_eq!(
        put(json!({"name":"unsaved","validation":{"pattern":"["}}))
            .await
            .1["reason"],
        "INVALID_ATTRIBUTE_PATTERN"
    );
    assert_eq!(get().await.1["data"], json!([row]));
    let updated=put(json!({"key":"ignored","display_order":888,"name":"Area","options":null,"validation":null,"enabled":false})).await.1["data"].clone();
    for k in [
        "key",
        "options",
        "display_order",
        "id",
        "validation",
        "created_at",
        "required",
    ] {
        assert_eq!(updated[k], row[k]);
    }
    assert_eq!(updated["name"], "Area");
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/user-attributes?enabled=true",
            None,
            token
        )
        .await
        .1["data"],
        json!([])
    );
    let second = post(json!({"key":"other","name":"Other","type":"date"}))
        .await
        .1;
    assert_eq!(second["data"]["enabled"], false);
    assert!(second["data"]["options"].is_null());
    let other_id = second["data"]["id"].as_str().unwrap();
    let sort = |v: Value| api(&app, "PUT", &reorder, Some(json!({"ids":v})), token);
    assert_eq!(
        sort(json!([id, other_id, id])).await.1["data"]["message"],
        "Reorder successful"
    );
    let before = get().await.1;
    assert_eq!(before["data"][0]["id"], other_id);
    assert_eq!(before["data"][0]["options"], json!([]));
    assert_eq!(before["data"][1]["display_order"], 2);
    assert_eq!(
        sort(json!([id, uuid::Uuid::now_v7().to_string()])).await.0,
        404
    );
    assert_eq!(sort(json!([])).await.0, 200);
    assert_eq!(get().await.1, before);
    assert_eq!(
        put(json!({"options":[],"validation":{}})).await.1["data"]["validation"],
        json!({})
    );
    for key in ["a", "b"] {
        for attr in [id, other_id] {
            sqlx::query("INSERT INTO user_attribute_values(id,user_id,attribute_id,value,created_us,updated_us) VALUES(?,?,?,'keep',1,1)").bind(uuid::Uuid::now_v7().to_string()).bind(key).bind(attr).execute(&db).await.unwrap();
        }
    }
    let count = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_attribute_values WHERE attribute_id=?",
        )
        .bind(id)
        .fetch_one(&db)
    };
    sqlx::query("CREATE TRIGGER deny_archive BEFORE UPDATE OF deleted_us ON user_attribute_definitions BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 500);
    assert_eq!(count().await.unwrap(), 2);
    sqlx::query("DROP TRIGGER deny_archive")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "DELETE", &path, None, token).await.1["data"]["message"],
        "Attribute definition deleted successfully"
    );
    assert_eq!(count().await.unwrap(), 0);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_attribute_values WHERE attribute_id=?"
        )
        .bind(other_id)
        .fetch_one(&db)
        .await
        .unwrap(),
        2
    );
    let deleted: i64 =
        sqlx::query_scalar("SELECT deleted_us FROM user_attribute_definitions WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(deleted > 0);
    assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 404);
    assert_eq!(put(json!({"name":"no resurrection"})).await.0, 404);
    assert_eq!(
        post(json!({"key":"region","name":"New","type":"text"}))
            .await
            .0,
        200
    );
}
