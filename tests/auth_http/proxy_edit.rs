use super::*;

const DATA: &str = "admin/proxies/data";

#[tokio::test]
async fn original_form_roundtrips_nullable_fields_and_rotates_the_canonical_reference() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let old = uuid::Uuid::now_v7().to_string();
    let new = uuid::Uuid::now_v7().to_string();
    let alias = uuid::Uuid::now_v7().to_string();
    let data = json!({"data":{"accounts":[],"proxies":[
        {"name":"backup","protocol":"http","host":"backup.invalid","port":80},
        {"name":"primary","protocol":"https","host":"primary.invalid","port":443,"username":"user","password":old,"proxy_key":alias,"expires_at":1900000000,"expiry_warn_days":7}
    ]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(data), jwt).await.1["data"]["proxy_created"],
        2
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM upstream_proxies ORDER BY name")
        .fetch_all(&db)
        .await
        .unwrap();
    let path = format!("admin/proxies/{}", ids[1]);
    let detail = api(&app, "GET", &path, None, jwt).await;
    assert_eq!(detail.0, 200);
    assert!(detail.1["data"]["password"] == old && detail.1["data"].get("account_count").is_none());
    let first=api(&app,"PUT",&path,Some(json!({"name":" renamed ","username":null,"fallback_mode":"proxy","backup_proxy_id":ids[0]})),jwt).await;
    assert_eq!(first.0, 200);
    let saved = &first.1["data"];
    assert_eq!(saved["name"], "renamed");
    assert_eq!(saved["expires_at"], "2030-03-17T17:46:40Z");
    assert!(saved["password"] == old && saved["username"] == "user");
    assert_eq!(saved["backup_proxy_id"], ids[0]);
    assert!(saved.get("account_count").is_none() && saved.get("identity_tag").is_none());
    assert!(api(&app, "GET", &path, None, jwt).await.1["data"] == *saved);
    let null_pass = api(
        &app,
        "PUT",
        &path,
        Some(json!({"expires_at":null,"password":null})),
        jwt,
    )
    .await
    .1;
    assert!(null_pass["data"]["expires_at"].is_null() && null_pass["data"]["password"] == old);
    let failed = api(
        &app,
        "PUT",
        &path,
        Some(json!({"name":"bad","backup_proxy_id":null})),
        jwt,
    )
    .await;
    assert_eq!(failed.0, 400);
    assert_eq!(failed.1["reason"], "PROXY_BACKUP_REQUIRED");
    let rotated=api(&app,"PUT",&path,Some(json!({"protocol":"socks5","host":" moved.invalid ","port":1080,"password":format!(" {new} "),"status":"inactive","fallback_mode":"direct","backup_proxy_id":null,"expiry_warn_days":0})),jwt).await;
    assert_eq!(rotated.0, 200);
    let row = &rotated.1["data"];
    assert!(row["password"] == new && row["name"] == "renamed" && row["id"] == ids[1]);
    assert!(row["backup_proxy_id"].is_null() && row["expiry_warn_days"] == 0);
    // An opaque legacy alias still identifies the same proxy. Its previous wire key no longer does.
    let old_wire = format!("https|primary.invalid|443|user|{old}");
    let new_wire = format!("socks5|moved.invalid|1080|user|{new}");
    let rows=[&old_wire,&new_wire,&alias].map(|key| json!({"name":"linked","platform":"anthropic","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7().to_string()},"proxy_key":key}));
    let r = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"accounts":rows,"proxies":[]}})),
        jwt,
    )
    .await
    .1;
    assert_eq!(r["data"]["account_created"], 2);
    assert_eq!(r["data"]["account_failed"], 1);
    let pack = api(&app, "GET", &format!("{DATA}?ids={}", ids[1]), None, jwt)
        .await
        .1;
    assert!(pack["data"]["proxies"][0]["proxy_key"] == new_wire);
}

#[tokio::test]
async fn edit_requires_current_admin_and_rolls_back_conflicts() {
    let (_dir, app, db) = fixture().await;
    let auth = login_only(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let other = login(&app, "b").await;
    let missing = format!("admin/proxies/{}", uuid::Uuid::now_v7());
    for (token, status) in [
        (None, 401),
        (other["access_token"].as_str(), 403),
        (jwt, 423),
    ] {
        assert_eq!(
            api(&app, "PUT", &missing, Some(json!({})), token).await.0,
            status
        );
    }
    admin_compliance::acknowledge_fixture(&app, jwt).await;
    assert_eq!(
        api(&app, "PUT", "admin/proxies/invalid", Some(json!({})), jwt)
            .await
            .0,
        400
    );
    let gone = api(&app, "PUT", &missing, Some(json!({})), jwt).await;
    assert_eq!(gone.0, 404);
    assert_eq!(gone.1["reason"], "PROXY_NOT_FOUND");
    let data = json!({"data":{"accounts":[],"proxies":[
        {"name":"A","protocol":"http","host":"a.invalid","port":80},
        {"name":"B","protocol":"http","host":"b.invalid","port":80}
    ]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(data), jwt).await.1["data"]["proxy_created"],
        2
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE name='A'")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/proxies/{id}");
    for (patch, status) in [
        (
            json!({"backup_proxy_id":uuid::Uuid::now_v7().to_string(),"name":"bad"}),
            500,
        ),
        (json!({"backup_proxy_id":id}), 400),
        (json!({"protocol":" http "}), 400),
        (json!({"expiry_warn_days":-1}), 400),
        (json!({"expires_at":253402300800i64}), 400),
        (json!({"port":"80"}), 400),
    ] {
        assert_eq!(api(&app, "PUT", &path, Some(patch), jwt).await.0, status);
    }
    let seed = json!({"data":{"proxies":[],"accounts":[{"name":"probe","platform":"openai","type":"apikey","proxy_key":"http|a.invalid|80||","credentials":{"api_key":uuid::Uuid::now_v7().to_string()}}]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(seed), jwt)
            .await
            .1["data"]["account_created"],
        1
    );
    sqlx::query("UPDATE upstream_account_data SET envelope=zeroblob(length(envelope))")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PUT",
            &path,
            Some(json!({"name":"display change"})),
            jwt
        )
        .await
        .0,
        200
    );
    let fail = api(
        &app,
        "PUT",
        &path,
        Some(json!({"name":"bad","host":"changed.invalid"})),
        jwt,
    )
    .await;
    assert_eq!(fail.0, 503);
    assert_eq!(
        sqlx::query_as::<_, (String, String)>("SELECT name,host FROM upstream_proxies WHERE id=?")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap(),
        ("display change".into(), "a.invalid".into())
    );
}

#[tokio::test]
async fn two_simultaneous_partial_edits_preserve_both_values() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let pack = json!({"data":{"proxies":[{"name":"test","protocol":"http","host":"p.invalid","port":80}],"accounts":[]}});
    assert_eq!(
        api(&app, "POST", DATA, Some(pack), jwt).await.1["data"]["proxy_created"],
        1
    );
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/proxies/{id}");
    let (a, b) = tokio::join!(
        api(&app, "PUT", &path, Some(json!({"name":"renamed"})), jwt),
        api(&app, "PUT", &path, Some(json!({"expiry_warn_days":5})), jwt)
    );
    assert_eq!((a.0, b.0), (200, 200));
    assert_eq!(
        sqlx::query_as::<_, (String, i64)>("SELECT name,expiry_warn_days FROM upstream_proxies")
            .fetch_one(&db)
            .await
            .unwrap(),
        ("renamed".into(), 5)
    );
}

#[tokio::test]
async fn identical_endpoints_keep_distinct_uuids_and_never_guess_ambiguous_backup_references() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let a = uuid::Uuid::now_v7().to_string();
    let b = uuid::Uuid::now_v7().to_string();
    let proxies = json!([
        {"name":"A","protocol":"http","host":"a.invalid","port":80,"proxy_key":a},
        {"name":"B","protocol":"http","host":"b.invalid","port":80,"proxy_key":b}
    ]);
    let account = |name: &str, key: &str| json!({"name":name,"platform":"openai","type":"apikey","credentials":{"api_key":uuid::Uuid::now_v7().to_string()},"proxy_key":key});
    let pack =
        json!({"data":{"proxies":proxies,"accounts":[account("for A",&a),account("for B",&b)]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(pack), jwt)
            .await
            .1["data"]["account_created"],
        2
    );
    let before: Vec<(String, String)> =
        sqlx::query_as("SELECT id,proxy_id FROM upstream_accounts ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_proxies WHERE name='A'")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/proxies/{id}");
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"host":"b.invalid"})), jwt)
            .await
            .0,
        200
    );
    let after: Vec<(String, String)> =
        sqlx::query_as("SELECT id,proxy_id FROM upstream_accounts ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(before, after);
    let wire = "http|b.invalid|80||";
    let attempt = json!({"data":{"proxies":[{"name":"conflict","protocol":"http","host":"b.invalid","port":80,"status":"inactive"}],"accounts":[account("ambiguous",wire),account("opaque",&a)]}});
    let report = api(&app, "POST", "admin/accounts/data", Some(attempt), jwt)
        .await
        .1;
    assert_eq!(report["data"]["proxy_failed"], 1);
    assert_eq!(report["data"]["account_failed"], 1);
    assert_eq!(report["data"]["account_created"], 1);
    let only_account = json!({"data":{"proxies":[],"accounts":[account("ambiguous",wire)]}});
    let report = api(&app, "POST", "admin/accounts/data", Some(only_account), jwt)
        .await
        .1;
    assert_eq!(report["data"]["account_failed"], 1);
    assert_eq!(
        report["data"]["errors"][0]["message"],
        "proxy_key not found or ambiguous"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM upstream_proxies WHERE host='b.invalid' AND status='active'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        2
    );
    // Moving one UUID away makes B's original canonical reference unambiguous again.
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"host":"c.invalid"})), jwt)
            .await
            .0,
        200
    );
    let pack = json!({"data":{"proxies":[],"accounts":[account("back to B",wire)]}});
    assert_eq!(
        api(&app, "POST", "admin/accounts/data", Some(pack), jwt)
            .await
            .1["data"]["account_created"],
        1
    );
    let restored:String=sqlx::query_scalar("SELECT p.name FROM upstream_accounts a JOIN upstream_proxies p ON p.id=a.proxy_id WHERE a.name='back to B'").fetch_one(&db).await.unwrap();
    assert_eq!(restored, "B");
}

#[tokio::test]
async fn status_changes_from_both_importers_validate_bound_probes_before_commit() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    let proxy = json!({"name":"Primary","protocol":"http","host":"proxy.invalid","port":80});
    let seed = json!({"data":{"proxies":[proxy],"accounts":[{
        "name":"Bound","proxy_key":"http|proxy.invalid|80||","platform":"openai","type":"apikey",
        "credentials":{"api_key":uuid::Uuid::now_v7().to_string()}
    }]}});
    let result = api(&app, "POST", "admin/accounts/data", Some(seed), jwt).await;
    assert_eq!(result.1["data"]["account_created"], 1);

    let (id, envelope): (String, Vec<u8>) =
        sqlx::query_as("SELECT account_id,envelope FROM upstream_account_data")
            .fetch_one(&db)
            .await
            .unwrap();
    let proxy_id: String = sqlx::query_scalar("SELECT proxy_id FROM upstream_accounts WHERE id=?")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    let mut changed = proxy;
    changed["status"] = json!("inactive");
    let data = json!({"data":{"proxies":[changed],"accounts":[]}});
    for route in ["admin/proxies/data", "admin/accounts/data"] {
        sqlx::query("UPDATE upstream_account_data SET envelope=zeroblob(length(envelope)) WHERE account_id=?")
            .bind(&id).execute(&db).await.unwrap();
        assert_eq!(
            api(&app, "POST", route, Some(data.clone()), jwt).await.0,
            503
        );
        let status: String = sqlx::query_scalar("SELECT status FROM upstream_proxies WHERE id=?")
            .bind(&proxy_id)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(status, "active");
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(&envelope)
            .bind(&id)
            .execute(&db)
            .await
            .unwrap();
        let retry = api(&app, "POST", route, Some(data.clone()), jwt).await;
        assert_eq!(retry.1["data"]["proxy_reused"], 1);
        let path = format!("admin/proxies/{proxy_id}");
        assert_eq!(
            api(&app, "GET", &path, None, jwt).await.1["data"]["status"],
            "inactive"
        );
        assert_eq!(
            api(&app, "PUT", &path, Some(json!({"status":"active"})), jwt)
                .await
                .0,
            200
        );
    }
    sqlx::query("DELETE FROM upstream_account_data WHERE account_id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("admin/proxies/{proxy_id}");
    assert_eq!(
        api(&app, "PUT", &path, Some(json!({"status":"inactive"})), jwt)
            .await
            .0,
        503
    );
    assert_eq!(
        api(&app, "GET", &path, None, jwt).await.1["data"]["status"],
        "active"
    );
}
