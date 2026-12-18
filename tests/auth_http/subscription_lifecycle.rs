use super::*;

const ID: &str = "01234567-8910-4000-8000-000000000001";
const ROOT: &str = "admin/subscriptions";
const FAR: i64 = 4_100_000_000_000_000;

#[tokio::test]
async fn legacy_scoped_extend_retries_preserve_expiry_and_require_verified_receipts() {
    use sha2::{Digest, Sha256};
    let hash = |text: &str| hex::encode(Sha256::digest(text.as_bytes()));
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let session = login(&app, "a").await;
    let policy = r#"{"rules":[],"global_permissions":["subscriptions.extend"]}"#;
    let (status,key) = api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"enabled":true,"name":"old writer","policy":serde_json::from_str::<Value>(policy).unwrap()})), session["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let id = key["data"]["item"]["id"].as_str().unwrap();
    sqlx::query("UPDATE scoped_admin_api_keys SET policy=? WHERE id=?")
        .bind(policy)
        .bind(id)
        .execute(&db)
        .await
        .unwrap();
    let actor = format!("admin-key:{id}:{}", hash(policy));
    let scope = format!(
        "scoped-admin:{}",
        hash(&format!("admin.subscriptions.extend\0{actor}"))
    );
    let fingerprint = hash(&format!(
        "POST\n/api/v1/admin/subscriptions/:id/extend\n{actor}\n{{\"subscription_id\":\"{ID}\",\"body\":{{\"days\":2}}}}"
    ));
    for (k, response) in [
        (
            "done",
            Some(json!({"id":ID,"notes":"historic"}).to_string()),
        ),
        ("reserved", None),
    ] {
        sqlx::query("INSERT INTO legacy_scoped_admin_receipts(scope,key_hash,fingerprint,expires_us,extend_response) VALUES(?,?,?,?,?)")
            .bind(&scope).bind(hash(k)).bind(&fingerprint).bind(FAR).bind(response).execute(&db).await.unwrap();
    }
    for (k, days, expected) in [("done", 2, 200), ("done", 3, 409), ("reserved", 2, 503)] {
        let req = Request::post(format!("/api/v1/{ROOT}/{ID}/extend"))
            .header("content-type", "application/json")
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("idempotency-key", k)
            .body(Body::from(json!({"days":days}).to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status().as_u16(), expected);
        if expected == 200 {
            assert_eq!(res.headers()["x-idempotency-replayed"], "true");
            let body: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
            assert_eq!(body["data"], json!({"id":ID}));
        }
    }
    let expires: i64 =
        sqlx::query_scalar("SELECT expires_at_us FROM user_subscriptions WHERE id=?")
            .bind(ID)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(expires, FAR);
}

#[tokio::test]
async fn scoped_extensions_isolate_replays_and_return_only_authorized_fields() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let keys = "admin/settings/admin-api-keys";
    let mut issued = Vec::new();
    for permissions in [
        vec!["subscriptions.extend"],
        vec!["subscriptions.extend", "subscriptions.read"],
        vec!["subscriptions.read"],
    ] {
        let (status, body) = api(
            &app,
            "POST",
            keys,
            Some(
                json!({"enabled":true,"name":"extend","policy":{"global_permissions":permissions}}),
            ),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        issued.push(body["data"].clone());
    }
    let call = async |index: usize, days: i64| {
        let req = Request::post(format!("/api/v1/{ROOT}/{ID}/extend"))
            .header("x-api-key", issued[index]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .header("idempotency-key", "shared")
            .body(Body::from(json!({"days":days}).to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let replay = res.headers().contains_key("x-idempotency-replayed");
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        (status, replay, body)
    };
    assert_eq!(call(2, 1).await.0, 403);
    let (first, second) = tokio::join!(call(0, 1), call(0, 1));
    assert_eq!((first.0, second.0), (200, 200));
    assert_ne!(first.1, second.1);
    assert_eq!(first.2, second.2);
    assert_eq!(first.2["data"], json!({"id":ID}));
    assert_eq!(call(0, -1).await.0, 409);
    let (status, replay, body) = call(1, -1).await;
    assert_eq!((status, replay), (200, false));
    assert_eq!(body["data"]["user_id"], "b");
    assert!(body["data"].get("user").is_none());
    assert_eq!(call(1, -1).await, (200, true, body));
    let end: i64 = sqlx::query_scalar("SELECT expires_at_us FROM user_subscriptions WHERE id=?")
        .bind(ID)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(end, FAR);
    let key_id = issued[0]["item"]["id"].as_str().unwrap();
    sqlx::query("UPDATE scoped_admin_api_keys SET policy=? WHERE id=?")
        .bind(
            json!({"global_permissions":["subscriptions.extend","subscriptions.read"]}).to_string(),
        )
        .bind(key_id)
        .execute(&db)
        .await
        .unwrap();
    let (status, replay, body) = call(0, 1).await;
    assert_eq!((status, replay), (200, false));
    assert_eq!(body["data"]["user_id"], "b");
    assert_eq!(
        api(&app, "DELETE", &format!("{keys}/{key_id}"), None, jwt)
            .await
            .0,
        200
    );
    assert_eq!(call(0, 1).await.0, 401);
}

#[tokio::test]
async fn scoped_lifecycle_and_reset_require_independent_permissions_and_filter_receipts() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let keys = "admin/settings/admin-api-keys";
    let mut issued = Vec::new();
    for perms in [
        vec!["subscriptions.revoke"],
        vec!["subscriptions.restore"],
        vec!["subscriptions.reset"],
        vec![
            "subscriptions.restore",
            "subscriptions.reset",
            "subscriptions.read",
        ],
    ] {
        let (status, body) = api(
            &app,
            "POST",
            keys,
            Some(json!({"name":"lifecycle","enabled":true,"policy":{"global_permissions":perms}})),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        issued.push(body["data"].clone());
    }
    let call = async |i: usize, method: &str, suffix: &str| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{ROOT}/{ID}{suffix}"))
            .header("x-api-key", issued[i]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from(r#"{"daily":true}"#))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let body: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
        (status, body["data"].clone())
    };
    for (i, method, suffix) in [
        (0, "POST", "/restore"),
        (1, "DELETE", ""),
        (2, "GET", ""),
        (1, "POST", "/reset-quota"),
    ] {
        assert_eq!(call(i, method, suffix).await.0, 403);
    }
    assert_eq!(
        call(2, "POST", "/reset-quota").await,
        (200, json!({"id":ID}))
    );
    assert_eq!(
        call(0, "POST", "/revoke").await,
        (200, json!({"message":"Subscription revoked successfully"}))
    );
    assert_eq!(call(1, "POST", "/restore").await, (200, json!({"id":ID})));
    assert_eq!(call(0, "DELETE", "").await.0, 200);
    for suffix in ["/restore", "/reset-quota"] {
        let (status, data) = call(3, "POST", suffix).await;
        assert_eq!(status, 200);
        assert_eq!(data["user_id"], "b");
        assert_eq!(data["daily_usage_usd"].as_f64(), Some(0.0));
        assert!(data.get("user").is_none() && data.get("reset_cards").is_none());
    }
    let revoke = format!("{keys}/{}", issued[0]["item"]["id"].as_str().unwrap());
    assert_eq!(api(&app, "DELETE", &revoke, None, jwt).await.0, 200);
    assert_eq!(call(0, "POST", "/revoke").await.0, 401);
    let actors: Vec<String> =
        sqlx::query_scalar("SELECT actor_id FROM subscription_admin_events ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(actors, vec!["a"; 4]);
}

async fn seed(db: &sqlx::SqlitePool) {
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO groups(id,name,platform,subscription_type) VALUES('g','one','openai','subscription'),('g2','two','OpenAI','subscription'),('g3','three','anthropic','subscription');").execute(db).await.unwrap();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,daily_usage,notes) VALUES(?,'b','g',2,?,'42.1234567891','keep')").bind(ID).bind(FAR).execute(db).await.unwrap();
    sqlx::query("INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) VALUES('c',?,'b','g','available',2,?,'manual','issue','batch',0,1,2)").bind(ID).bind(FAR).execute(db).await.unwrap();
}
#[tokio::test]
async fn endpoints_require_admin_and_restore_same_entitlement_without_reissuing_cards() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let a = login_only(&app, "a").await;
    let admin = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let member = b["access_token"].as_str();
    let path = format!("{ROOT}/{ID}");
    for (method, url) in [
        ("POST", format!("{path}/revoke")),
        ("DELETE", path.clone()),
        ("POST", format!("{path}/restore")),
    ] {
        for (t, code) in [(None, 401), (member, 403), (admin, 423)] {
            assert_eq!(api(&app, method, &url, None, t).await.0, code);
        }
    }
    admin_compliance::acknowledge_fixture(&app, admin).await;
    assert_eq!(
        api(&app, "POST", &format!("{ROOT}/bad/restore"), None, admin)
            .await
            .0,
        400
    );
    let rev = format!("{path}/revoke");
    let restore = format!("{path}/restore");
    assert_eq!(
        api(&app, "POST", &restore, None, admin).await.1["reason"],
        "SUBSCRIPTION_NOT_REVOKED"
    );
    let (x, y) = tokio::join!(
        api(&app, "DELETE", &path, None, admin),
        api(&app, "POST", &rev, None, admin)
    );
    let (ok, bad) = if x.0 == 200 { (x, y) } else { (y, x) };
    assert_eq!(ok.1["data"]["message"], "Subscription revoked successfully");
    assert_eq!(
        (bad.0, bad.1["reason"].as_str()),
        (404, Some("SUBSCRIPTION_NOT_FOUND"))
    );
    assert_eq!(
        api(&app, "GET", "subscriptions/active", None, member)
            .await
            .1["data"],
        json!([])
    );
    assert_eq!(api(&app, "GET", &path, None, admin).await.0, 404);
    let (x, y) = tokio::join!(
        api(&app, "POST", &restore, None, admin),
        api(&app, "POST", &restore, None, admin)
    );
    let (ok, bad) = if x.0 == 200 { (x, y) } else { (y, x) };
    assert_eq!(ok.1["data"]["id"], ID);
    assert_eq!(ok.1["data"]["status"], "active");
    assert_eq!(ok.1["data"]["reset_cards"]["available_count"], 0);
    assert_eq!(
        (bad.0, bad.1["reason"].as_str()),
        (409, Some("SUBSCRIPTION_NOT_REVOKED"))
    );
    let detail = api(&app, "GET", &path, None, admin).await.1;
    assert_eq!(detail["data"]["reset_cards"]["available_count"], 1);
    assert_eq!(
        detail["data"]["daily_usage_points"].to_string(),
        "42.1234567891"
    );
    assert_eq!(
        api(&app, "GET", "subscriptions/active", None, member)
            .await
            .1["data"][0]["id"],
        ID
    );
    assert_eq!(
        sqlx::query_as::<_, (String, String)>(
            "SELECT actor_id,action FROM subscription_admin_events ORDER BY id"
        )
        .fetch_all(&db)
        .await
        .unwrap(),
        [
            ("a".into(), "revoke".into()),
            ("a".into(), "restore".into())
        ]
    );
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &rev, None, admin).await.0, 503);
}
#[tokio::test]
async fn revoke_reschedules_only_owner_and_platform_and_restore_rechecks_all_conflicts() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    let path = format!("{ROOT}/{ID}");
    let restore = format!("{path}/restore");
    sqlx::raw_sql("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,status) VALUES('other','b','g2',1,4000000000000000,'suspended'); INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,expected_activation_us,created_at_us,updated_at_us) VALUES('p','b','g','openai',1,'payment','PENDING',9,1,1),('q','a','g','openai',2,'payment','PENDING',9,1,1),('r','b','g3','anthropic',3,'payment','PENDING',9,1,1);").execute(&db).await.unwrap();
    assert_eq!(api(&app, "DELETE", &path, None, t).await.0, 200);
    assert_eq!(
        sqlx::query_as::<_, (String, i64)>(
            "SELECT blocked_by,expected_activation_us FROM pending_subscriptions WHERE id='p'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        ("other".into(), 4_000_000_000_000_000)
    );
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM pending_subscriptions WHERE id<>'p' AND expected_activation_us=9 AND blocked_by IS NULL").fetch_one(&db).await.unwrap(),2);
    for step in [
        "UPDATE pending_subscriptions SET status='CANCELLED' WHERE id='p'",
        "UPDATE user_subscriptions SET expires_at_us=2 WHERE id='other'; INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,status) VALUES('replacement','b','g',1,2,'expired')",
        "UPDATE user_subscriptions SET deleted_at=3 WHERE id='replacement'; UPDATE pending_subscriptions SET status='PENDING' WHERE id='p'",
    ] {
        sqlx::raw_sql(step).execute(&db).await.unwrap();
        let (code, error) = api(&app, "POST", &restore, None, t).await;
        assert_eq!(
            (code, error["reason"].as_str()),
            (409, Some("SUBSCRIPTION_RESTORE_CONFLICT"))
        );
    }
    sqlx::raw_sql("UPDATE pending_subscriptions SET status='CANCELLED' WHERE id='p'; UPDATE groups SET deleted_at=3 WHERE id='g'").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", &restore, None, t).await.1["reason"],
        "SUBSCRIPTION_RESTORE_CONFLICT"
    );
    sqlx::raw_sql("UPDATE groups SET deleted_at=NULL; UPDATE user_subscriptions SET expires_at_us=8 WHERE group_id='g'").execute(&db).await.unwrap();
    assert_eq!(
        api(&app, "POST", &restore, None, t).await.1["data"]["status"],
        "expired"
    );
}

#[tokio::test]
async fn restore_racing_the_released_queue_does_not_duplicate_an_entitlement() {
    let (dir, app, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    let path = format!("{ROOT}/{ID}");
    sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,expected_activation_us,blocked_by,created_at_us,updated_at_us) VALUES('p','b','g2','openai',7,'payment','order','PENDING',?,?,1,1)").bind(FAR).bind(ID).execute(&db).await.unwrap();
    assert_eq!(api(&app, "DELETE", &path, None, t).await.0, 200);
    let restore = format!("{path}/restore");
    let (result, run) = tokio::join!(
        api(&app, "POST", &restore, None, t),
        easyapi::expire_and_activate(&store, chrono_tz::UTC)
    );
    run.unwrap();
    assert_eq!(
        (result.0, result.1["reason"].as_str()),
        (409, Some("SUBSCRIPTION_RESTORE_CONFLICT"))
    );
    let state:(String,String,i64,i64)=sqlx::query_as("SELECT p.status,s.group_id,(SELECT count(*) FROM user_subscriptions WHERE user_id='b' AND deleted_at IS NULL),(SELECT count(*) FROM subscription_admin_events) FROM pending_subscriptions p JOIN user_subscriptions s ON s.id=p.activated_subscription_id").fetch_one(&db).await.unwrap();
    assert_eq!(state, ("ACTIVATED".into(), "g2".into(), 1, 1));
}
#[tokio::test]
async fn failed_audit_rolls_back_term_and_pending_schedule() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let a = login(&app, "a").await;
    let t = a["access_token"].as_str();
    let path = format!("{ROOT}/{ID}/revoke");
    sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,expected_activation_us,blocked_by,created_at_us,updated_at_us) VALUES('p','b','g','openai',1,'payment','PENDING',9,?,1,1)").bind(ID).execute(&db).await.unwrap();
    sqlx::query("CREATE TRIGGER reject_event BEFORE INSERT ON subscription_admin_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(api(&app, "POST", &path, None, t).await.0, 503);
    assert_eq!(sqlx::query_as::<_,(i64,String,i64)>("SELECT s.deleted_at IS NULL,p.blocked_by,p.expected_activation_us FROM user_subscriptions s JOIN pending_subscriptions p ON p.blocked_by=s.id").fetch_one(&db).await.unwrap(),(1,ID.into(),9));
    sqlx::query("DROP TRIGGER reject_event")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", &path, None, t).await.0, 200);
    assert!(sqlx::query_scalar::<_,bool>("SELECT p.blocked_by IS NULL AND p.expected_activation_us=s.deleted_at AND p.status='PENDING' FROM pending_subscriptions p CROSS JOIN user_subscriptions s").fetch_one(&db).await.unwrap());
}
