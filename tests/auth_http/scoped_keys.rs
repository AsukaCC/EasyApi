use super::*;

#[tokio::test]
async fn model_defaults_permission_reads_only_the_two_global_catalogs() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let route = "admin/groups/models-list-candidates";
    let retired = "admin/accounts/antigravity/default-model-mapping";
    assert_eq!(api(&app, "GET", retired, None, jwt).await.0, 404);
    let (status, aliases) = api(&app, "GET", route, None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(aliases["data"]["models"][0], "gpt-5.6-sol");
    let member = login(&app, "b").await;
    assert_eq!(
        api(&app, "GET", route, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let (status,created)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"catalog reader","enabled":true,"policy":{"global_permissions":["models.defaults.read"]}})),jwt).await;
    assert_eq!(status, 200);
    for (path, status) in [
        (route, 200),
        (retired, 404),
        ("admin/groups/models-list-candidates?platform=grok", 200),
        ("admin/groups/models-list-candidates?platform=openai", 200),
        (
            "admin/groups/00000000-0000-7000-8000-000000000001/models-list-candidates",
            403,
        ),
        ("admin/accounts", 403),
    ] {
        let req = Request::get(format!("/api/v1/{path}"))
            .header("x-api-key", created["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status().as_u16(), status);
        if status == 200 {
            let reply: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
            if path.ends_with("=grok") {
                assert_eq!(reply["data"]["models"], json!([]));
            } else if path == route {
                assert_eq!(reply, aliases);
            } else {
                assert_eq!(reply["data"]["models"][0], "gpt-5.6-sol");
            }
        }
    }
}

#[tokio::test]
async fn audit_body_is_redacted_in_details_and_capture_limit_preserves_the_request() {
    let (_dir, app, _db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    for (body, oversize) in [
        (
            json!({"name":"metadata","nested":[{"serviceAccountJson":"sensitive-fixture","publicKey":"sensitive-fixture","login_username":"sensitive-fixture","provider_key":"stripe"}]}),
            false,
        ),
        (json!({"name":"large","padding":"x".repeat(262145)}), true),
    ] {
        let (status, _) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(body),
            token,
        )
        .await;
        assert_eq!(status, 200);
        let (_, page) = api(
            &app,
            "GET",
            "admin/audit-logs?action=admin.settings.admin_api_keys.create",
            None,
            token,
        )
        .await;
        let first = &page["data"]["items"][0];
        assert!(first.get("request_body").is_none());
        let (_, detail) = api(
            &app,
            "GET",
            &format!("admin/audit-logs/{}", first["id"].as_str().unwrap()),
            None,
            token,
        )
        .await;
        let text = detail["data"]["request_body"].as_str().unwrap();
        if oversize {
            assert_eq!(text, "<body omitted: exceeds 262144 bytes>");
        } else {
            let redacted: Value = serde_json::from_str(text).unwrap();
            assert_eq!(redacted["name"], "metadata");
            assert_eq!(
                redacted["nested"][0],
                json!({"serviceAccountJson":"***","publicKey":"***","login_username":"***","provider_key":"stripe"})
            );
        }
    }
}

#[tokio::test]
async fn lifecycle_audit_detail_preserves_query_order_and_masks_sensitive_values() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str().unwrap();
    let path = format!(
        "admin/settings/admin-api-keys?view=compact&%74oken=fixture-one&view=full&proxy_key=fixture-two&note={token}&nested=password%3Dfixture-three"
    );
    let (status, _) = api(
        &app,
        "POST",
        &path,
        Some(json!({"name":"fixture"})),
        Some(token),
    )
    .await;
    assert_eq!(status, 200);
    let (_, list) = api(
        &app,
        "GET",
        "admin/audit-logs?action=admin.settings.admin_api_keys.create",
        None,
        Some(token),
    )
    .await;
    let id = list["data"]["items"][0]["id"].as_str().unwrap();
    let (_, detail) = api(
        &app,
        "GET",
        &format!("admin/audit-logs/{id}"),
        None,
        Some(token),
    )
    .await;
    let query = detail["data"]["extra"]["query"].as_str().unwrap();
    assert!(query == "view=compact&token=***&view=full&proxy_key=***&note=***&nested=***");
}

#[tokio::test]
async fn lifecycle_audit_records_actions_and_privilege_changes_without_issued_secrets() {
    let (_dir, app, _db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let root = "admin/settings/admin-api-keys";
    let input = json!({"name":"fixture","enabled":true});
    let (status, created) = api(&app, "POST", root, Some(input.clone()), token).await;
    assert_eq!(status, 200);
    let id = created["data"]["item"]["id"].as_str().unwrap();
    let path = format!("{root}/{id}");
    let mut upgrade = input;
    upgrade["policy"] = json!({"full_access":true});
    assert_eq!(
        api(&app, "PUT", &path, Some(upgrade.clone()), token)
            .await
            .0,
        400
    );
    upgrade["confirm_full_access"] = json!(true);
    assert_eq!(api(&app, "PUT", &path, Some(upgrade), token).await.0, 200);
    let (status, rotated) = api(&app, "POST", &format!("{path}/rotate"), None, token).await;
    assert_eq!(status, 200);
    assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 200);
    assert_eq!(
        api(&app, "DELETE", &format!("{path}/record"), None, token)
            .await
            .0,
        200
    );
    let (_, page) = api(
        &app,
        "GET",
        "admin/audit-logs?action=admin.settings.admin_api_keys",
        None,
        token,
    )
    .await;
    let rows = page["data"]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for (r, action) in rows.iter().rev().zip([
        "create",
        "update",
        "update",
        "rotate.create",
        "delete",
        "record.delete",
    ]) {
        assert_eq!(
            r["action"],
            format!("admin.settings.admin_api_keys.{action}")
        );
        assert_eq!(r["actor_user_id"], "a");
        assert_eq!(r["auth_method"], "jwt");
    }
    assert_eq!(rows[3]["extra"]["full_access_before"], false);
    assert_eq!(rows[3]["extra"]["full_access"], true);
    assert_eq!(rows[4]["status_code"], 400);
    assert_eq!(rows[2]["extra"]["admin_key_id"], id);
    let serialized = page.to_string();
    for raw in [
        token.unwrap(),
        created["data"]["key"].as_str().unwrap(),
        rotated["data"]["key"].as_str().unwrap(),
    ] {
        assert!(!serialized.contains(raw));
    }
}

#[tokio::test]
async fn create_and_edit_scoped_key_enforce_scope_and_full_access_confirmation() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let root = "admin/settings/admin-api-keys";
    let mut input =
        json!({"name":"  fixture  ","enabled":true,"policy":{"global_permissions":["promo.read"]}});
    for (field, value, reason) in [
        (
            "policy",
            json!({"global_permissions":["accounts.read"]}),
            "INVALID_ADMIN_KEY_POLICY",
        ),
        (
            "policy",
            json!({"rules":[{"permissions":["users.read"]}]}),
            "INVALID_ADMIN_KEY_POLICY",
        ),
        (
            "policy",
            json!({"full_access":true}),
            "ADMIN_KEY_FULL_ACCESS_CONFIRMATION_REQUIRED",
        ),
        (
            "allowed_ips",
            json!(["bad-address"]),
            "INVALID_ADMIN_KEY_IP",
        ),
        (
            "expires_at",
            json!("2000-01-01T00:00:00Z"),
            "INVALID_ADMIN_KEY_EXPIRY",
        ),
    ] {
        let mut invalid = input.clone();
        invalid[field] = value;
        let (status, err) = api(&app, "POST", root, Some(invalid), token).await;
        assert_eq!(status, 400);
        assert_eq!(err["reason"], reason);
    }
    let (status, reply) = api(&app, "POST", root, Some(input.clone()), token).await;
    assert_eq!(status, 200);
    let item = &reply["data"]["item"];
    assert_eq!(item["name"], "fixture");
    assert_eq!(item["created_by"], "a");
    assert_eq!(item["allowed_ips"], json!([]));
    let id = item["id"].as_str().unwrap();
    let key = reply["data"]["key"].as_str().unwrap();
    assert!(id.len() == 24 && key.starts_with(&format!("adm_sc_{id}_")));
    let path = format!("{root}/{id}");
    input["policy"] = json!({"full_access":true});
    assert_eq!(
        api(&app, "PUT", &path, Some(input.clone()), token).await.1["reason"],
        "ADMIN_KEY_FULL_ACCESS_CONFIRMATION_REQUIRED"
    );
    input["confirm_full_access"] = json!(true);
    let (status, updated) = api(&app, "PUT", &path, Some(input.clone()), token).await;
    assert_eq!(status, 200);
    assert_eq!(updated["data"]["policy"]["full_access"], true);
    assert!(updated["data"].get("key").is_none());
    input["confirm_full_access"] = json!(false);
    assert_eq!(
        api(&app, "PUT", &path, Some(input.clone()), token).await.0,
        200
    );
    sqlx::query("UPDATE scoped_admin_api_keys SET expires_us=1000000 WHERE id=?")
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    input["expires_at"] = json!("1970-01-01T00:00:01Z");
    input["policy"] = json!({"rules":[{"permissions":["accounts.read"],"all_groups":true,"account_types":["oauth"]}]});
    assert_eq!(
        api(&app, "PUT", &path, Some(input.clone()), token).await.0,
        200
    );
    assert_eq!(api(&app, "DELETE", &path, None, token).await.0, 200);
    assert_eq!(api(&app, "PUT", &path, Some(input), token).await.0, 404);
}

#[tokio::test]
async fn rotation_replaces_only_the_scoped_secret_and_preserves_restrictions() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let id = hex::encode(&uuid::Uuid::now_v7().as_bytes()[..12]);
    let prefix = format!("adm_sc_{id}");
    let old = format!(
        "{prefix}_{}",
        hex::encode(Sha256::digest(uuid::Uuid::now_v7().as_bytes()))
    );
    sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES(?,'sample','',?,?,1,'[]','{\"global_permissions\":[\"promo.read\"]}','a',1,1,'')")
        .bind(&id).bind(&prefix).bind(hex::encode(Sha256::digest(old.as_bytes()))).execute(&db).await.unwrap();
    let root = "admin/settings/admin-api-keys";
    let rotate = format!("{root}/{id}/rotate");
    sqlx::query("CREATE TRIGGER fixture_rotation_conflict BEFORE UPDATE OF key_hash ON scoped_admin_api_keys BEGIN SELECT RAISE(IGNORE); END")
        .execute(&db).await.unwrap();
    let (status, conflict) = api(&app, "POST", &rotate, None, token).await;
    assert_eq!(status, 409);
    assert_eq!(conflict["reason"], "ADMIN_KEY_CONFLICT");
    assert!(conflict.get("data").is_none());
    let unchanged: String =
        sqlx::query_scalar("SELECT key_hash FROM scoped_admin_api_keys WHERE id=?")
            .bind(&id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(unchanged == hex::encode(Sha256::digest(old.as_bytes())));
    sqlx::query("DROP TRIGGER fixture_rotation_conflict")
        .execute(&db)
        .await
        .unwrap();
    let (status, reply) = api(&app, "POST", &rotate, None, token).await;
    assert_eq!(status, 200);
    let data = &reply["data"];
    let new = data["key"].as_str().unwrap();
    assert!(new.starts_with(&format!("{prefix}_")) && new.len() == old.len() && new != old);
    assert_eq!(data["item"]["id"], id);
    assert_eq!(
        data["item"]["policy"]["global_permissions"],
        json!(["promo.read"])
    );
    let saved: String = sqlx::query_scalar("SELECT key_hash FROM scoped_admin_api_keys WHERE id=?")
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(saved == hex::encode(Sha256::digest(new.as_bytes())));
    for (key, expected) in [(old.as_str(), 401), (new, 200)] {
        let req = Request::builder()
            .uri("/api/v1/admin/promo-codes")
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            expected
        );
    }
    let list = api(&app, "GET", root, None, token).await.1.to_string();
    assert!(!list.contains(new) && !list.contains(&saved));
    sqlx::query("UPDATE scoped_admin_api_keys SET enabled=0,expires_us=1 WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let (status, reply) = api(&app, "POST", &rotate, None, token).await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"]["item"]["enabled"], false);
    assert!(!reply["data"]["item"]["expires_at"].is_null());
    sqlx::query("UPDATE scoped_admin_api_keys SET revoked_us=1 WHERE id=?")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &rotate, None, token).await.0, 404);
}

#[tokio::test]
async fn admin_revokes_once_before_hiding_scoped_key_and_preserves_history() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let root = "admin/settings/admin-api-keys";
    let key = format!("{root}/sample");
    let record = format!("{key}/record");
    sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES('sample','sample','','','synthetic',1,'[]','{}','a',1,1,'')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO audit_logs(id,created_us,extra) VALUES('history',1,'{\"admin_key_id\":\"sample\"}')").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "DELETE", &key, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "DELETE", &key, None, token).await.1["code"],
        "STEP_UP_TOTP_NOT_ENABLED"
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    let (status, error) = api(&app, "DELETE", &record, None, token).await;
    assert_eq!(status, 404);
    assert_eq!(error["reason"], "ADMIN_KEY_NOT_FOUND");
    let (one, two) = tokio::join!(
        api(&app, "DELETE", &key, None, token),
        api(&app, "DELETE", &key, None, token)
    );
    let (ok, other) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!((ok.0, other.0), (200, 404));
    assert_eq!(ok.1["data"]["message"], "管理密钥已永久撤销");
    let revoked = api(&app, "GET", root, None, token).await.1;
    let item = &revoked["data"]["items"][0];
    assert_eq!(item["enabled"], false);
    assert_eq!(item["revoked_at"], item["updated_at"]);
    assert_eq!(api(&app, "DELETE", &record, None, token).await.0, 200);
    assert_eq!(api(&app, "DELETE", &record, None, token).await.0, 404);
    assert_eq!(
        api(&app, "GET", root, None, token).await.1["data"]["items"],
        json!([])
    );
    assert!(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM audit_logs WHERE id='history') AND EXISTS(SELECT 1 FROM scoped_admin_api_keys WHERE id='sample' AND deleted_us IS NOT NULL)").fetch_one(&db).await.unwrap());
}

#[tokio::test]
async fn audit_reads_require_full_key_and_audit_clear_requires_interactive_admin() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let id = hex::encode(&uuid::Uuid::now_v7().as_bytes()[..12]);
    let raw = format!(
        "adm_sc_{id}_{}",
        hex::encode(Sha256::digest(uuid::Uuid::now_v7().as_bytes()))
    );
    sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES(?,'fixture','','',?,1,'[]','{\"global_permissions\":[\"promo.read\"]}','a',1,1,'')")
        .bind(&id).bind(hex::encode(Sha256::digest(raw.as_bytes()))).execute(&db).await.unwrap();
    let event = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO audit_logs(id,created_us,action) VALUES(?,1,'fixture')")
        .bind(&event)
        .execute(&db)
        .await
        .unwrap();
    let root = "/api/v1/admin/audit-logs";
    let detail = format!("{root}/{event}");
    let clear = format!("{root}/clear");
    for full in [false, true] {
        if full {
            sqlx::query("UPDATE scoped_admin_api_keys SET policy='{\"full_access\":true}'")
                .execute(&db)
                .await
                .unwrap();
        }
        for (method, path) in [
            ("GET", root),
            ("GET", detail.as_str()),
            ("POST", clear.as_str()),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("x-api-key", &raw)
                .header(
                    "authorization",
                    format!("Bearer {}", admin["access_token"].as_str().unwrap()),
                )
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(request).await.unwrap();
            let expected = if full && method == "GET" { 200 } else { 403 };
            assert_eq!(res.status().as_u16(), expected);
            let body: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
            if expected == 403 {
                assert_eq!(
                    body[if full { "reason" } else { "code" }],
                    if full {
                        "STEP_UP_ADMIN_API_KEY_FORBIDDEN"
                    } else {
                        "FORBIDDEN"
                    },
                    "{method} {path}"
                );
            }
        }
    }
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM audit_logs WHERE id=?)")
            .bind(event)
            .fetch_one(&db)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn scoped_request_audit_retains_verified_identity_and_actual_response() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let id = hex::encode(&uuid::Uuid::now_v7().as_bytes()[..12]);
    let key = format!(
        "adm_sc_{id}_{}",
        hex::encode(Sha256::digest(uuid::Uuid::now_v7().as_bytes()))
    );
    let wrong = format!(
        "adm_sc_{id}_{}",
        hex::encode(Sha256::digest(uuid::Uuid::now_v7().as_bytes()))
    );
    sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES(?,'fixture','','',?,1,'[]','{\"global_permissions\":[\"promo.read\"]}','a',1,1,'')")
        .bind(&id).bind(hex::encode(Sha256::digest(key.as_bytes()))).execute(&db).await.unwrap();
    let path = "/api/v1/admin/promo-codes";
    for (method, raw, expected) in [
        ("GET", &wrong, 401),
        ("POST", &key, 403),
        ("GET", &key, 200),
        ("GET", &key, 401),
    ] {
        if expected == 401 && raw == &key {
            sqlx::query("UPDATE scoped_admin_api_keys SET revoked_us=1")
                .execute(&db)
                .await
                .unwrap();
        }
        let req = Request::builder()
            .method(method)
            .uri(format!("{path}?secret=fixture-query"))
            .header("user-agent", "fixture-browser")
            .header("x-api-key", raw)
            .body(Body::from("fixture-body"))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            expected
        );
    }
    let (status, page) = api(
        &app,
        "GET",
        "admin/audit-logs?auth_method=admin_api_key",
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["data"]["total"], 4);
    let rows = page["data"]["items"].as_array().unwrap();
    for (row, status) in rows.iter().zip([401, 200, 403, 401]) {
        assert_eq!(row["status_code"], status);
        assert_eq!(row["path"], path);
        assert_eq!(row["user_agent"], "fixture-browser");
        assert_eq!(row["action"], "admin.api_key.request");
    }
    for row in &rows[..3] {
        assert_eq!(row["actor_user_id"], "a");
        assert_eq!(row["extra"]["admin_key_id"], id);
        assert_eq!(row["extra"]["full_access"], false);
    }
    assert_eq!(rows[2]["extra"]["denial_reason"], "permission_denied");
    assert!(rows[3].get("actor_user_id").is_none() && rows[3].get("extra").is_none());
    let leaked:i64=sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE request_body<>'' OR credential_masked<>'' OR path LIKE '%fixture-query%'").fetch_one(&db).await.unwrap();
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn scoped_promo_write_and_delete_are_independent() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    login(&app, "a").await;
    let id = hex::encode(&uuid::Uuid::now_v7().as_bytes()[..12]);
    let key = format!(
        "adm_sc_{id}_{}",
        hex::encode(Sha256::digest(uuid::Uuid::now_v7().as_bytes()))
    );
    let hash = hex::encode(Sha256::digest(key.as_bytes()));
    sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES(?,'test','','',?,1,'[]','{\"global_permissions\":[\"promo.write\"]}','a',1,1,'')").bind(&id).bind(hash).execute(&db).await.unwrap();
    let root = "/api/v1/admin/promo-codes";
    let pool = db.clone();
    let during_body = Body::from_stream(futures_util::stream::once(async move {
        sqlx::query("UPDATE scoped_admin_api_keys SET policy='{}'")
            .execute(&pool)
            .await
            .unwrap();
        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
            br#"{"code":"revoked","bonus_amount":1}"#,
        ))
    }));
    let req = Request::builder()
        .method("POST")
        .uri(root)
        .header("x-api-key", &key)
        .header("content-type", "application/json")
        .body(during_body)
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 403);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM promo_codes WHERE code='REVOKED'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sqlx::query(
        "UPDATE scoped_admin_api_keys SET policy='{\"global_permissions\":[\"promo.write\"]}'",
    )
    .execute(&db)
    .await
    .unwrap();
    let call = |method: &str, path: &str, payload: Value| {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("x-api-key", &key)
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap();
        app.clone().oneshot(req)
    };
    assert_eq!(call("GET", root, Value::Null).await.unwrap().status(), 403);
    let created = call("POST", root, json!({"bonus_amount":1,"code":"spring"}))
        .await
        .unwrap();
    assert_eq!(created.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(created.into_body(), 65536).await.unwrap()).unwrap();
    let item = format!("{root}/{}", body["data"]["id"].as_str().unwrap());
    assert_eq!(
        call("PUT", &item, json!({"status":"disabled"}))
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        call("DELETE", &item, Value::Null).await.unwrap().status(),
        403
    );
    sqlx::query("UPDATE scoped_admin_api_keys SET policy='{\"global_permissions\":[\"promo.delete\"]}' WHERE id=?").bind(&id).execute(&db).await.unwrap();
    assert_eq!(
        call("PUT", &item, json!({"status":"active"}))
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        call("DELETE", &item, Value::Null).await.unwrap().status(),
        200
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM promo_codes WHERE code='SPRING'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let (all, scoped): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(CASE WHEN action='admin.api_key.request' THEN 1 END) FROM audit_logs WHERE path LIKE '/api/v1/admin/promo-codes%'",
    ).fetch_one(&db).await.unwrap();
    assert_eq!((all, scoped), (7, 7));
}

#[tokio::test]
async fn promo_key_requires_an_active_creator_and_allowed_peer_and_omits_users() {
    use sha2::{Digest, Sha256};
    let (_dir, app, db) = fixture().await;
    login(&app, "a").await;
    let id = hex::encode(&uuid::Uuid::now_v7().as_bytes()[..12]);
    let key = format!(
        "adm_sc_{id}_{}",
        hex::encode(Sha256::digest(uuid::Uuid::now_v7().as_bytes()))
    );
    let hash = hex::encode(Sha256::digest(key.as_bytes()));
    sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES(?,'test','','',?,1,'[\"192.0.2.0/24\"]','{\"global_permissions\":[\"promo.read\"]}','a',1,1,'')").bind(&id).bind(hash).execute(&db).await.unwrap();
    let code = uuid::Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO promo_codes VALUES(?,'case','1.00000000',90,1,1,'active',NULL,NULL,1,1)",
    )
    .bind(&code)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO promo_code_usages VALUES('one',?,'b','1.00000000',100)")
        .bind(&code)
        .execute(&db)
        .await
        .unwrap();
    let path = format!("/api/v1/admin/promo-codes/{code}/usages");
    let proxied = app.clone().layer(axum::Extension(
        "10.0.0.0/8, ::1"
            .parse::<easyapi::TrustedProxies>()
            .unwrap(),
    ));
    for (peer, forwarded, real, expected, recorded) in [
        (
            "10.0.0.2:80",
            "198.51.100.9, 192.0.2.40, 10.0.0.1",
            "",
            200,
            "192.0.2.40",
        ),
        (
            "198.51.100.1:80",
            "192.0.2.1",
            "192.0.2.40",
            401,
            "192.0.2.40",
        ),
        (
            "[::1]:80",
            "192.0.2.1, invalid",
            "192.0.2.41",
            200,
            "192.0.2.41",
        ),
        (
            "10.0.0.2:80",
            "192.0.2.1, invalid",
            "invalid",
            401,
            "192.0.2.41",
        ),
    ] {
        let req = Request::builder()
            .uri(&path)
            .header("x-api-key", &key)
            .header("x-forwarded-for", forwarded)
            .header("x-real-ip", real)
            .extension(axum::extract::ConnectInfo(
                peer.parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            proxied
                .clone()
                .oneshot(req)
                .await
                .unwrap()
                .status()
                .as_u16(),
            expected
        );
        let used: String =
            sqlx::query_scalar("SELECT last_used_ip FROM scoped_admin_api_keys WHERE id=?")
                .bind(&id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(used, recorded);
    }
    let call = |peer: &str| {
        let req = Request::builder()
            .uri(&path)
            .header("x-api-key", &key)
            .extension(axum::extract::ConnectInfo(
                peer.parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req)
    };
    assert_eq!(call("198.51.100.1:1").await.unwrap().status(), 401);
    let res = call("192.0.2.1:1").await.unwrap();
    assert_eq!(res.status(), 200);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    let row = &body["data"]["items"][0];
    assert_eq!(row["user_id"], "b");
    assert!(row.get("user").is_none());
    for (update, status) in [
        ("UPDATE scoped_admin_api_keys SET policy='{}'", 403),
        ("UPDATE scoped_admin_api_keys SET expires_us=1", 401),
        (
            "UPDATE scoped_admin_api_keys SET expires_us=NULL,revoked_us=1",
            401,
        ),
        (
            "UPDATE scoped_admin_api_keys SET revoked_us=NULL,created_by='b'",
            401,
        ),
    ] {
        sqlx::query(update).execute(&db).await.unwrap();
        assert_eq!(call("192.0.2.1:1").await.unwrap().status().as_u16(), status);
    }
}

#[tokio::test]
async fn scoped_key_inventory_hides_removed_rows_and_never_serializes_hashes() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    for (id, revoked, deleted) in [
        ("visible", None, None),
        ("revoked", Some(12_i64), None),
        ("removed", Some(13), Some(14_i64)),
    ] {
        sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip,revoked_us,deleted_us) VALUES(?,?,'','prefix',?,?,'[]','{}','a',1,1,'',?,?)").bind(id).bind(id).bind(uuid::Uuid::now_v7().to_string()).bind(revoked.is_none()).bind(revoked).bind(deleted).execute(&db).await.unwrap();
    }
    let path = "admin/settings/admin-api-keys";
    assert_eq!(
        api(&app, "GET", path, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    let (code, res) = api(&app, "GET", path, None, admin["access_token"].as_str()).await;
    assert_eq!(code, 200);
    let items = res["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .any(|v| v["id"] == "revoked" && !v["revoked_at"].is_null() && v["enabled"] == false)
    );
    for v in items {
        assert!(v["id"] != "removed" && v.get("key_hash").is_none() && v.get("hash").is_none());
    }
    assert!(
        res["data"]["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "promo.read" && p["scope"] == "global")
    );
}

#[tokio::test]
async fn running_version_requires_admin_and_leaves_the_release_cache_empty() {
    let (_dir, app, db) = fixture().await;
    let route = "admin/system/version";
    assert_eq!(api(&app, "GET", route, None, None).await.0, 401);
    let member = login(&app, "b").await;
    assert_eq!(
        api(&app, "GET", route, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let admin = login(&app, "a").await;
    let (status, response) = api(&app, "GET", route, None, admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    assert_eq!(
        response["data"],
        json!({"version":env!("CARGO_PKG_VERSION")})
    );
    let cached: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM system_release_cache")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(cached, 0);
}

#[tokio::test]
async fn system_reader_sees_cached_release_without_other_administrative_access() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let (status, created) = api(
        &app,
        "POST",
        "admin/settings/admin-api-keys",
        Some(json!({
            "name":"version reader","enabled":true,"policy":{"global_permissions":["system.read"]}
        })),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let key = created["data"]["key"].as_str().unwrap();
    let info = json!({"name":"Release","body":"notes","published_at":"2026-01-01T00:00:00Z",
        "html_url":"https://example.test/releases","assets":[{"name":"example","download_url":"https://example.test/asset","size":1}]});
    sqlx::query("INSERT INTO system_release_cache VALUES('AsukaCC/EasyApi',0,unixepoch()*1000000,'v8.7.6',?)")
        .bind(info.to_string()).execute(&db).await.unwrap();
    for (path, expected) in [
        ("admin/system/version", 200),
        ("admin/system/check-updates", 200),
        ("admin/accounts", 403),
    ] {
        let request = Request::get(format!("/api/v1/{path}"))
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status().as_u16(), expected);
        if expected == 200 {
            let value: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap())
                    .unwrap();
            let data = &value["data"];
            if path.ends_with("/version") {
                assert_eq!(data, &json!({"version":env!("CARGO_PKG_VERSION")}));
            } else {
                assert_eq!(data["cached"], true);
                assert_eq!(data["latest_version"], "8.7.6");
                assert_eq!(data["release_info"], info);
            }
        }
    }
    let member = login(&app, "b").await;
    assert_eq!(
        api(
            &app,
            "GET",
            "admin/system/rollback-versions",
            None,
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
}

#[tokio::test]
async fn backup_import_receipts_are_isolated_between_management_keys() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let issue = async |name: &str, policy: Value| {
        let full = policy["full_access"] == true;
        let (status, reply) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(json!({"name":name,"enabled":true,"confirm_full_access":full,"policy":policy})),
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        reply["data"]["key"].as_str().unwrap().to_owned()
    };
    let first = issue("import one", json!({"full_access":true})).await;
    let second = issue("import two", json!({"full_access":true})).await;
    let limited = issue("reader", json!({"global_permissions":["system.read"]})).await;
    let send = async |key: &str, method: &str, route: &str, body: Value| {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/admin/{route}"))
            .header("x-api-key", key)
            .header("idempotency-key", "shared-import-fixture")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        app.clone().oneshot(request).await.unwrap()
    };
    let pack = |name: &str| {
        json!({"data":{"proxies":[],"accounts":[{"platform":"openai","type":"apikey",
        "name":name,"credentials":{"api_key":format!("synthetic-{name}")}}]}})
    };
    for (key, name, status, replay) in [
        (&first, "one", 200, false),
        (&first, "one", 200, true),
        (&first, "two", 409, false),
        (&second, "two", 200, false),
    ] {
        let reply = send(key, "POST", "accounts/data", pack(name)).await;
        assert_eq!(reply.status().as_u16(), status);
        assert_eq!(
            reply
                .headers()
                .get("x-idempotency-replayed")
                .map(|v| v.to_str().unwrap()),
            replay.then_some("true")
        );
        if status == 200 {
            let body: Value =
                serde_json::from_slice(&to_bytes(reply.into_body(), 65536).await.unwrap()).unwrap();
            assert_eq!(body["data"]["account_created"], 1);
        }
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upstream_accounts")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
    for route in ["accounts/data", "proxies/data", "accounts/data/preflight"] {
        assert_eq!(
            send(&limited, "POST", route, pack("denied")).await.status(),
            403
        );
    }
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    for route in ["accounts/data", "proxies/data"] {
        assert_eq!(send(&first, "GET", route, Value::Null).await.status(), 403);
    }
}
