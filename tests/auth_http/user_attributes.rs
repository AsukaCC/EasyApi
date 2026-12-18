use super::*;

#[tokio::test]
async fn attributes_preserve_omitted_values_identity_and_atomicity() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let token = admin["access_token"].as_str();
    let uid = uuid::Uuid::now_v7().to_string();
    let path = format!("admin/users/{uid}/attributes");
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,role,password_hash) VALUES(?,'attr@example.test','user','unused')").bind(&uid).execute(&db).await.unwrap();
    let tag = uuid::Uuid::now_v7().to_string();
    let limit = uuid::Uuid::now_v7().to_string();
    for (id, kind, rules) in [
        (&tag, "text", json!({"max_length":6})),
        (&limit, "number", json!({"min":0,"max":10})),
    ] {
        sqlx::query("INSERT INTO user_attribute_definitions(id,key,name,type,validation,created_us,updated_us) VALUES(?,?,?,?,?,0,0)").bind(id).bind(kind).bind(kind).bind(kind).bind(rules.to_string()).execute(&db).await.unwrap();
    }
    let data = Some(json!({"values":{&tag:"initial"}}));
    for (method, payload) in [("GET", None), ("PUT", data)] {
        assert_eq!(api(&app, method, &path, payload.clone(), None).await.0, 401);
        assert_eq!(
            api(
                &app,
                method,
                &path,
                payload,
                ordinary["access_token"].as_str()
            )
            .await
            .0,
            403
        );
    }
    let put = |vals: Value| api(&app, "PUT", &path, Some(json!({"values":vals})), token);
    let (s, first) = put(json!({&tag:"first",&limit:"+03"})).await;
    assert_eq!(s, 200);
    let first = &first["data"];
    let item = first
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["attribute_id"] == tag)
        .unwrap();
    assert_eq!(item["user_id"], uid);
    assert_eq!(item.as_object().unwrap().len(), 6);
    for values in [
        json!({&tag:"second",&limit:"11"}),
        json!({&tag:"学学习"}),
        json!({&limit:"3.0"}),
    ] {
        let (s, e) = put(values).await;
        assert_eq!(
            (s, e["reason"].as_str()),
            (400, Some("ATTRIBUTE_VALIDATION_FAILED"))
        );
        assert_eq!(&api(&app, "GET", &path, None, token).await.1["data"], first);
    }
    // Updates are ordered by definition ID. Fail the second UPDATE only if the
    // first one's new value is already visible inside this very transaction.
    let (a, b, va, vb) = if tag < limit {
        (&tag, &limit, "second", "4")
    } else {
        (&limit, &tag, "4", "second")
    };
    sqlx::query(&format!("CREATE TRIGGER fail_second BEFORE UPDATE ON user_attribute_values WHEN NEW.attribute_id='{b}' AND EXISTS(SELECT 1 FROM user_attribute_values WHERE attribute_id='{a}' AND value='{va}') BEGIN SELECT RAISE(ABORT,'fixture'); END")).execute(&db).await.unwrap();
    let before: Vec<(String, i64)> =
        sqlx::query_as("SELECT value,updated_us FROM user_attribute_values ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(put(json!({a:va,b:vb})).await.0, 500);
    let after: Vec<(String, i64)> =
        sqlx::query_as("SELECT value,updated_us FROM user_attribute_values ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(after, before);
    sqlx::query("DROP TRIGGER fail_second")
        .execute(&db)
        .await
        .unwrap();
    let (s, changed) = put(json!({&tag:""})).await;
    assert_eq!(s, 200);
    let rows = changed["data"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["value"] == ""
        && r["id"] == item["id"]
        && r["created_at"] == item["created_at"]));
    assert!(
        rows.iter()
            .any(|r| r["attribute_id"] == limit && r["value"] == "+03")
    );
    sqlx::query("UPDATE user_attribute_definitions SET enabled=0 WHERE id=?")
        .bind(&limit)
        .execute(&db)
        .await
        .unwrap();
    let (s, e) = put(json!({&tag:"other",&limit:"4"})).await;
    assert_eq!(
        (s, e["reason"].as_str()),
        (404, Some("ATTRIBUTE_DEFINITION_NOT_FOUND"))
    );
    assert_eq!(put(json!({})).await.1["data"], changed["data"]);
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(json!({&tag:"other"})).await.0, 503);
    assert_eq!(api(&app, "GET", &path, None, token).await.0, 503);
}

#[tokio::test]
async fn editor_validates_options_and_go_pattern_rules_without_rewriting_values() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let owner = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'options@example.test','unused','user')").bind(&owner).execute(&db).await.unwrap();
    let path = format!("admin/users/{owner}/attributes");
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let kinds = ["select", "multi_select", "text"];
    let [single, multi, text] = kinds.map(|_| uuid::Uuid::now_v7().to_string());
    for (kind, id) in kinds.into_iter().zip([&single, &multi, &text]) {
        let opts = json!([{"value":"east"},{"value":"west"}]);
        let rules = if kind == "text" {
            json!({"pattern":r"^\w+-[\d]+$","message":"Use code-N"})
        } else {
            json!({})
        };
        sqlx::query("INSERT INTO user_attribute_definitions(id,key,name,type,options,validation,required,created_us,updated_us) VALUES(?,?,?,?,?,?,1,1,1)").bind(id).bind(kind).bind(kind).bind(kind).bind(opts.to_string()).bind(rules.to_string()).execute(&db).await.unwrap();
    }
    let put = |vals: Value| api(&app, "PUT", &path, Some(json!({"values":vals})), token);
    for (id, v) in [
        (&single, "east"),
        (&multi, r#"["east"," west "]"#),
        (&multi, " east , west "),
        (&text, "A_b-09"),
    ] {
        let (s, resp) = put(json!({id:v})).await;
        assert_eq!(s, 200);
        assert!(
            resp["data"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["attribute_id"] == *id && r["value"] == v)
        );
    }
    let before = api(&app, "GET", &path, None, token).await.1;
    for (id, v, msg) in [
        (&single, " east ", "select: invalid option"),
        (
            &multi,
            r#"["west"," invalid "]"#,
            "multi_select: invalid option invalid",
        ),
        (&text, "", "text is required"),
        (&text, "区-1", "Use code-N"),
        (&text, "abc-９", "Use code-N"),
    ] {
        let (s, e) = put(json!({id:v})).await;
        assert_eq!(
            (s, e["reason"].as_str(), e["message"].as_str()),
            (400, Some("ATTRIBUTE_VALIDATION_FAILED"), Some(msg))
        );
    }
    assert_eq!(before, api(&app, "GET", &path, None, token).await.1);
}
