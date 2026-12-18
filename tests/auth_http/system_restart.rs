use super::*;
use axum::http::HeaderMap;

const PATH: &str = "/api/v1/admin/system/restart";

async fn restart(app: &Router, jwt: &str, key: &str) -> (u16, HeaderMap, Value) {
    let req = Request::post(PATH)
        .header("authorization", format!("Bearer {jwt}"))
        .header("idempotency-key", key)
        .body(Body::empty())
        .unwrap();
    let (parts, body) = app.clone().oneshot(req).await.unwrap().into_parts();
    let data = serde_json::from_slice(&to_bytes(body, 65536).await.unwrap()).unwrap();
    (parts.status.as_u16(), parts.headers, data)
}

async fn generation(db: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT restart_generation FROM system_operation_state WHERE singleton=1")
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn restart_requires_full_access_and_concurrent_replays_schedule_once() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let member = login(&app, "b").await;
    assert_eq!(
        restart(&app, member["access_token"].as_str().unwrap(), "member")
            .await
            .0,
        403
    );
    let (status, key) = api(&app, "POST", "admin/settings/admin-api-keys",
        Some(json!({"name":"system reader","enabled":true,"policy":{"global_permissions":["system.read"]}})), Some(jwt)).await;
    assert_eq!(status, 200);
    let req = Request::post(PATH)
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .header("idempotency-key", "readonly")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 403);
    assert_eq!(generation(&db).await, 0);

    let (first, second) = tokio::join!(restart(&app, jwt, "repeat"), restart(&app, jwt, "repeat"));
    assert_eq!((first.0, second.0), (200, 200));
    assert_eq!(first.2, second.2);
    assert_eq!(first.2["data"]["message"], "Service restart initiated");
    let replayed: Vec<_> = [first.1, second.1]
        .into_iter()
        .filter_map(|h| h.get("x-idempotency-replayed").cloned())
        .collect();
    assert_eq!(replayed.len(), 1);
    assert_eq!(replayed[0], "true");
    assert_eq!(generation(&db).await, 1);
}

#[tokio::test]
async fn busy_restart_returns_owner_then_backs_off_until_retry() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    sqlx::query("UPDATE system_operation_state SET lock_owner='fixture',locked_us=(unixepoch()+120)*1000000").execute(&db).await.unwrap();
    let (status, headers, body) = restart(&app, jwt, "busy").await;
    assert_eq!(status, 409);
    assert_eq!(body["reason"], "SYSTEM_OPERATION_BUSY");
    assert_eq!(body["metadata"]["operation_id"], "fixture");
    assert_eq!(
        headers["retry-after"].to_str().unwrap(),
        body["metadata"]["retry_after"].as_str().unwrap()
    );
    sqlx::query("UPDATE system_operation_state SET lock_owner=NULL,locked_us=NULL")
        .execute(&db)
        .await
        .unwrap();
    let (status, headers, body) = restart(&app, jwt, "busy").await;
    assert_eq!(status, 409);
    assert!(headers.contains_key("retry-after"));
    assert_eq!(body["reason"], "IDEMPOTENCY_RETRY_BACKOFF");
    assert_eq!(generation(&db).await, 0);
    sqlx::query("UPDATE system_restart_receipts SET locked_us=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(restart(&app, jwt, "busy").await.0, 200);
    assert_eq!(generation(&db).await, 1);
}

#[tokio::test]
async fn migrated_success_replays_without_signalling_a_restart() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'fixture',0,'0','0','0')").execute(&db).await.unwrap();
    assert_eq!(restart(&app, jwt, "legacy-restart").await.0, 503);
    let op = "sysop-17e62bf87baf35121d2d6177";
    sqlx::query("INSERT INTO system_restart_receipts(scope,key_hash,fingerprint,status,operation_id,expires_us) VALUES('admin.system.restart',?,?,'succeeded',?,(unixepoch()+120)*1000000)")
        .bind("92aaa5658c4c4179bf9a6284cd4f4dde6d230bb3feb669b3f22a22353819f686")
        .bind("52b67018bcbe9988c0c568c1754a88e79e791cdf3ace7131f1d073722137226f").bind(op).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_restart_manifest VALUES(1,'fixture',1)")
        .execute(&db)
        .await
        .unwrap();
    let (status, headers, body) = restart(&app, jwt, "legacy-restart").await;
    assert_eq!(status, 200);
    assert_eq!(headers["x-idempotency-replayed"], "true");
    assert_eq!(body["data"]["operation_id"], op);
    assert_eq!(generation(&db).await, 0);
}

#[tokio::test]
async fn local_rollback_replaces_only_the_fixture_binary_and_replays_before_checking_backup() {
    let (dir, app, db) = fixture().await;
    let exe = dir.path().join("easyapi");
    let backup = dir.path().join("easyapi.backup");
    std::fs::write(&exe, b"new release").unwrap();
    std::fs::write(&backup, b"old release").unwrap();
    let app = app.layer(axum::Extension(exe.clone()));
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str().unwrap();
    let call = |body: &'static str| {
        let request = Request::post("/api/v1/admin/system/rollback")
            .header("authorization", format!("Bearer {jwt}"))
            .header("idempotency-key", "local-rollback")
            .body(Body::from(body))
            .unwrap();
        app.clone().oneshot(request)
    };
    assert_eq!(call("{").await.unwrap().status(), 400);
    let res = call("").await.unwrap();
    assert_eq!(res.status(), 200);
    let expected: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(expected["data"]["need_restart"], true);
    assert_eq!(expected["data"]["version"], "");
    assert_eq!(std::fs::read(&exe).unwrap(), b"old release");
    assert!(!backup.exists());
    let replay = call("{}").await.unwrap();
    assert_eq!(replay.status(), 200);
    assert_eq!(replay.headers()["x-idempotency-replayed"], "true");
    let data: Value =
        serde_json::from_slice(&to_bytes(replay.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(data, expected);
    assert_eq!(call(r#"{"version":"other"}"#).await.unwrap().status(), 409);
    assert_eq!(generation(&db).await, 0);
}

#[tokio::test]
async fn pending_install_is_recoverable_after_active_link_was_already_switched() {
    let (dir, _app, db) = fixture().await;
    let root = dir.path();
    let path = root.join("app.sqlite");
    let exe = root.join("easyapi");
    let backup = root.join("easyapi.backup");
    let stage = root.join(".easyapi-install-synthetic");
    std::fs::create_dir(&stage).unwrap();
    std::fs::write(stage.join("previous"), b"previous binary fixture").unwrap();
    std::fs::write(stage.join("next"), b"next binary fixture").unwrap();
    std::fs::hard_link(stage.join("next"), &exe).unwrap();
    std::fs::hard_link(stage.join("previous"), &backup).unwrap();
    sqlx::query("INSERT INTO system_install_switch VALUES(1,'.easyapi-install-synthetic',?,0)")
        .bind(exe.to_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let output = root.join("snapshot.sqlite");
    let key = path.with_added_extension("session-key");
    let error = easyapi::backup::snapshot(&path, &output, &key)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("installation switch is pending"));
    assert!(!output.exists());
    let store = easyapi::Store::open(&path).await.unwrap();
    store.recover_system_install(&exe).await.unwrap();
    store.recover_system_install(&exe).await.unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"next binary fixture");
    assert_eq!(std::fs::read(&backup).unwrap(), b"previous binary fixture");
    assert!(!stage.exists());
    easyapi::backup::snapshot(&path, &output, &key)
        .await
        .unwrap();
}
