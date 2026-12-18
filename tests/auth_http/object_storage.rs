use super::*;
use axum::{
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::IntoResponse,
};
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn backup_page_shares_credentials_and_checks_image_object_permissions() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let backup = "admin/backups/s3-config";
    let images = "admin/backups/image-storage";
    assert_eq!(
        api(&app, "GET", images, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let initial = api(&app, "GET", images, None, jwt).await.1;
    assert_eq!(initial["data"]["config"]["enabled"], false);
    assert_eq!(initial["data"]["config"]["prefix"], "images/");
    assert_eq!(initial["data"]["secret_configured"], false);

    let mut full_key = String::new();
    for (policy, full, expected) in [
        (
            json!({"global_permissions":["models.defaults.read"]}),
            false,
            403,
        ),
        (json!({"full_access":true}), true, 200),
    ] {
        let (status,result)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({
            "name":format!("storage-{full}"),"enabled":true,"confirm_full_access":full,"policy":policy})),jwt).await;
        assert_eq!(status, 200);
        let key = result["data"]["key"].as_str().unwrap();
        let request = Request::get(format!("/api/v1/{images}"))
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone()
                .oneshot(request)
                .await
                .unwrap()
                .status()
                .as_u16(),
            expected
        );
        if full {
            full_key = key.to_owned();
        }
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let calls = recorded.clone();
            async move {
                assert!(
                    headers["authorization"]
                        .to_str()
                        .unwrap()
                        .starts_with("AWS4-HMAC-SHA256 Credential=fixture-id/")
                );
                assert!(headers.contains_key("x-amz-content-sha256"));
                let payload = "easysub2api-image-storage-check";
                if method == Method::PUT {
                    assert_eq!(&body[..], payload.as_bytes());
                }
                calls
                    .lock()
                    .unwrap()
                    .push((method.clone(), uri.path().to_string()));
                if method == Method::GET {
                    payload.into_response()
                } else {
                    StatusCode::OK.into_response()
                }
            }
        },
    );
    let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let mut cfg = json!({"endpoint":origin,"bucket":"fixture-backup","access_key_id":"fixture-id",
        "secret_access_key":"synthetic-storage-secret","region":"auto","force_path_style":true});
    let (status, saved) = api(&app, "PUT", backup, Some(cfg.clone()), jwt).await;
    assert_eq!(status, 200);
    assert!(saved["data"].get("secret_access_key").is_none());
    cfg["secret_access_key"] = "".into();
    assert_eq!(
        api(&app, "PUT", backup, Some(cfg.clone()), jwt).await.0,
        200
    );
    assert_eq!(
        api(&app, "POST", &format!("{backup}/test"), Some(cfg), jwt)
            .await
            .1["data"]["ok"],
        true
    );

    let image = json!({"enabled":true,"reuse_backup_s3":true,"bucket":"fixture-images","prefix":"two words",
        "secret_access_key":"synthetic-discarded","access_key_id":"discarded"});
    let reply = api(&app, "PUT", images, Some(image.clone()), jwt).await;
    assert_eq!(reply.0, 200);
    assert_eq!(reply.1["data"]["access_key_id"], "");
    assert_eq!(reply.1["data"]["prefix"], "two words/");
    assert_eq!(
        api(&app, "GET", images, None, jwt).await.1["data"]["secret_configured"],
        true
    );
    assert_eq!(
        api(&app, "POST", &format!("{images}/test"), Some(image), jwt)
            .await
            .1["data"]["ok"],
        true
    );
    {
        let calls = calls.lock().unwrap();
        let methods: Vec<_> = calls.iter().map(|(m, _)| m.as_str()).collect();
        assert_eq!(methods, ["HEAD", "PUT", "GET", "DELETE"]);
        assert_eq!(calls[0].1, "/fixture-backup");
        assert!(
            calls[1]
                .1
                .starts_with("/fixture-images/two%20words/.easysub2api-connection-check-")
        );
        assert_eq!(calls[1].1, calls[2].1);
        assert_eq!(calls[1].1, calls[3].1);
    }
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "PUT", images, Some(json!({})), jwt).await.0, 403);
    assert_eq!(
        api(&app, "GET", images, None, jwt).await.1["data"]["config"]["enabled"],
        true
    );
    let request = Request::put(format!("/api/v1/{images}"))
        .header("x-api-key", full_key)
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(app.clone().oneshot(request).await.unwrap().status(), 403);
    let recorded: Vec<String> = sqlx::query_scalar(
        "SELECT request_body FROM audit_logs WHERE action='admin.backups.s3_config.update'",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(recorded.len(), 2);
    assert!(
        recorded
            .iter()
            .all(|body| !body.contains("synthetic-storage-secret") && !body.contains("fixture-id"))
    );
    task.abort();
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn imported_backup_catalog_downloads_require_step_up_and_preserve_part_order() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let member = login(&app, "b").await;
    let root = "admin/backups";
    let schedule = format!("{root}/schedule");
    let default_plan = api(&app, "GET", &schedule, None, jwt).await;
    assert_eq!(default_plan.0, 200);
    assert_eq!(
        default_plan.1["data"],
        json!({"enabled":false,"cron_expr":"","retain_count":10,"retain_days":14})
    );

    assert_eq!(
        api(&app, "GET", root, None, member["access_token"].as_str())
            .await
            .0,
        403
    );
    let mut tx = db.begin().await.unwrap();
    for record in [
        json!({"id":"a001beef","status":"completed","started_at":"2026-10-03T01:05:01+02:00","s3_key":"old/single.gz"}),
        json!({"id":"a002beef","backup_type":"postgres","status":"completed","started_at":"2026-10-02T23:10:00Z","unknown":"omit","parts":[
        {"index":2,"s3_key":"old/second.gz","size_bytes":5},{"index":1,"s3_key":"old/first part.gz","size_bytes":7}],
        "monthly_archive":{"dates":["2026-10-01"],"retain_count":0}}),
        json!({"id":"a003beef","status":"running","started_at":"2025-12-02T02:00:00Z"}),
    ] {
        store
            .import_backup_record(&mut tx, &serde_json::to_vec(&record).unwrap())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let list = api(&app, "GET", root, None, jwt).await.1;
    assert_eq!(list["data"]["items"][0]["id"], "a002beef");
    let path = format!("{root}/a002beef");
    let record = api(&app, "GET", &path, None, jwt).await.1;
    assert_eq!(list["data"]["items"][0], record["data"]);
    assert!(record["data"].get("unknown").is_none());
    assert_eq!(
        api(&app, "GET", &format!("{root}/absent"), None, jwt)
            .await
            .1["reason"],
        "BACKUP_NOT_FOUND"
    );
    let link = format!("{path}/download-url");
    assert_eq!(
        api(&app, "GET", &link, None, jwt).await.1["reason"],
        "BACKUP_S3_NOT_CONFIGURED"
    );
    assert_eq!(
        api(
            &app,
            "GET",
            &format!("{root}/a003beef/download-url"),
            None,
            jwt
        )
        .await
        .1["reason"],
        "BACKUP_NOT_COMPLETED"
    );
    let cfg = json!({"endpoint":"https://store.example.test","bucket":"fixture","access_key_id":"fixture-id","secret_access_key":"fixture-secret","force_path_style":true});
    assert_eq!(
        api(&app, "PUT", &format!("{root}/s3-config"), Some(cfg), jwt)
            .await
            .0,
        200
    );
    let (_, download) = api(&app, "GET", &link, None, jwt).await;
    let parts = download["data"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["index"], 1);
    assert_eq!(parts[0]["size_bytes"], 7);
    let url = reqwest::Url::parse(parts[0]["url"].as_str().unwrap()).unwrap();
    assert_eq!(url.path(), "/fixture/old/first%20part.gz");
    let params = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(params["X-Amz-Expires"], "3600");
    assert_eq!(
        params["response-content-disposition"],
        "attachment; filename=\"first part.gz\""
    );
    assert!(params.contains_key("X-Amz-Signature"));
    let single = api(
        &app,
        "GET",
        &format!("{root}/a001beef/download-url"),
        None,
        jwt,
    )
    .await
    .1;
    assert!(single["data"]["url"].is_string() && single["data"].get("parts").is_none());
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &link, None, jwt).await.0, 403);
    assert_eq!(api(&app, "GET", root, None, jwt).await.0, 200);
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn archived_backup_requires_confirmation_and_remains_retryable_after_partial_delete() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let mut tx = db.begin().await.unwrap();
    store.import_backup_record(&mut tx,br#"{"id":"f00dbeef","status":"completed","s3_key":"first",
        "monthly_archive":{"dates":["2026-10-01"],"retain_count":0},
        "parts":[{"index":2,"s3_key":"second","size_bytes":8},{"index":1,"s3_key":"first","size_bytes":8}]}"#).await.unwrap();
    tx.commit().await.unwrap();
    let path = "admin/backups/f00dbeef";
    assert_eq!(
        api(&app, "DELETE", path, None, jwt).await.1["reason"],
        "BACKUP_ARCHIVE_PROTECTED"
    );
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let mock = Router::new().fallback(move |method: Method, uri: Uri| {
        let calls = seen.clone();
        async move {
            assert_eq!(method, Method::DELETE);
            let mut calls = calls.lock().unwrap();
            calls.push(uri.path().to_owned());
            if calls.len() == 1 {
                StatusCode::INTERNAL_SERVER_ERROR
            } else {
                StatusCode::NO_CONTENT
            }
        }
    });
    let task = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let cfg = json!({"endpoint":endpoint,"bucket":"fixture","access_key_id":"fixture-id","secret_access_key":"fixture-secret","force_path_style":true});
    assert_eq!(
        api(&app, "PUT", "admin/backups/s3-config", Some(cfg), jwt)
            .await
            .0,
        200
    );
    let confirmed = format!("{path}?delete_archived=true");
    assert_eq!(api(&app, "DELETE", &confirmed, None, jwt).await.0, 500);
    assert_eq!(api(&app, "GET", path, None, jwt).await.0, 200);
    assert_eq!(
        api(&app, "DELETE", &confirmed, None, jwt).await.1["data"]["deleted"],
        true
    );
    assert_eq!(api(&app, "GET", path, None, jwt).await.0, 404);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            "/fixture/first",
            "/fixture/second",
            "/fixture/first",
            "/fixture/second"
        ]
    );
    task.abort();
}

#[tokio::test]
async fn manual_backup_returns_pending_and_uploads_a_sqlite_gzip() {
    use std::io::Read;
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let root = "admin/backups";
    assert_eq!(
        api(&app, "POST", root, None, jwt).await.1["reason"],
        "BACKUP_S3_NOT_CONFIGURED"
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let release = Arc::new(tokio::sync::Notify::new());
    let gate = release.clone();
    let mock = Router::new().fallback(move |method: Method, uri: Uri, bytes: Bytes| {
        let gate = gate.clone();
        async move {
            assert_eq!(method, Method::PUT);
            assert!(uri.path().ends_with(".sqlite.gz"));
            let mut header = [0; 16];
            flate2::read::GzDecoder::new(&bytes[..])
                .read_exact(&mut header)
                .unwrap();
            assert_eq!(&header, b"SQLite format 3\0");
            gate.notified().await;
            StatusCode::OK
        }
    });
    let task = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let cfg = json!({"endpoint":endpoint,"bucket":"fixture","access_key_id":"fixture-id","secret_access_key":"fixture-secret","force_path_style":true});
    assert_eq!(
        api(&app, "PUT", "admin/backups/s3-config", Some(cfg), jwt)
            .await
            .0,
        200
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "POST", root, None, jwt).await.0, 403);
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    let (status, reply) = api(&app, "POST", root, Some(json!({"expire_days":0})), jwt).await;
    assert_eq!(status, 202);
    let row = &reply["data"];
    assert_eq!(row["progress"], "pending");
    assert!(row.get("expires_at").is_none());
    assert_eq!(
        api(&app, "POST", root, None, jwt).await.1["reason"],
        "BACKUP_IN_PROGRESS"
    );
    release.notify_one();
    let path = format!("{root}/{}", row["id"].as_str().unwrap());
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        loop {
            let current = api(&app, "GET", &path, None, jwt).await.1;
            if current["data"]["status"] != "running" {
                assert_eq!(current["data"]["status"], "completed");
                assert!(current["data"]["size_bytes"].as_i64().unwrap() > 0);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    task.abort();
}

#[tokio::test]
async fn backup_schedule_edits_roundtrip_and_invalid_rules_leave_previous_config() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let path = "admin/backups/schedule";
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    let valid = json!({"enabled":true,"cron_expr":"TZ=Asia/Shanghai 0 4 * * *","retain_days":7,"retain_count":0,
        "monthly_archive":{"enabled":true,"retain_count":0,"include_month_end":true,"days":[31,12,31]}});
    let (status, saved) = api(&app, "PUT", path, Some(valid.clone()), jwt).await;
    assert_eq!(status, 200);
    assert_eq!(saved["data"]["monthly_archive"]["days"], json!([12, 31]));
    for (field, value, error) in [
        ("retain_count", json!(-1), "INVALID_BACKUP_RETENTION"),
        ("cron_expr", json!("@weekly"), "INVALID_CRON"),
        (
            "monthly_archive",
            json!({"enabled":true,"days":[]}),
            "INVALID_MONTHLY_ARCHIVE",
        ),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        let (status, response) = api(&app, "PUT", path, Some(bad), jwt).await;
        assert_eq!(status, 400);
        assert_eq!(response["reason"], error);
    }
    assert_eq!(
        api(&app, "GET", path, None, jwt).await.1["data"],
        saved["data"]
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn restarted_service_expires_stale_operations_before_cleaning_their_objects() {
    let (dir, app, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let removed = Arc::new(Mutex::new(Vec::new()));
    let seen = removed.clone();
    let mock = Router::new().fallback(move |method: Method, uri: Uri| {
        let seen = seen.clone();
        async move {
            assert_eq!(method, Method::DELETE);
            seen.lock().unwrap().push(uri.path().to_string());
            StatusCode::NO_CONTENT
        }
    });
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let cfg = json!({"endpoint":endpoint,"bucket":"fixture","access_key_id":"fixture-id","secret_access_key":"fixture-secret","force_path_style":true});
    assert_eq!(
        api(&app, "PUT", "admin/backups/s3-config", Some(cfg), jwt)
            .await
            .0,
        200
    );
    let old = "2001-04-01T00:00:00Z";
    let mut tx = db.begin().await.unwrap();
    for data in [
        json!({"id":"blocked","status":"running","started_at":old,"s3_key":"keep-on-failed-write"}),
        json!({"id":"stale","status":"running","progress":"uploading","started_at":old,"parts":[{"index":2,"s3_key":"part-2"},{"index":1,"s3_key":"part-1"}]}),
        json!({"id":"permanent","status":"running","started_at":old,"s3_key":"keep","monthly_archive":{"retain_count":0}}),
        json!({"id":"restore","status":"completed","started_at":old,"restore_started_at":old,"restore_status":"running","s3_key":"keep-restore"}),
        json!({"id":"legacy","status":"completed","started_at":old,"restore_status":"running"}),
    ] {
        store
            .import_backup_record(&mut tx, &serde_json::to_vec(&data).unwrap())
            .await
            .unwrap();
    }
    sqlx::query("CREATE TRIGGER refuse_interrupted_state BEFORE UPDATE ON backup_records WHEN OLD.id='blocked' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let worker = tokio::spawn(async move { store.run_backup_recovery().await });
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            let status = api(&app, "GET", "admin/backups/stale", None, jwt).await.1;
            let legacy = api(&app, "GET", "admin/backups/legacy", None, jwt).await.1;
            let restore = api(&app, "GET", "admin/backups/restore", None, jwt).await.1;
            if status["data"]["status"] == "failed"
                && removed.lock().unwrap().len() == 2
                && legacy["data"]["restore_started_at"].is_string()
                && restore["data"]["restore_status"] == "failed"
            {
                assert_eq!(legacy["data"]["restore_status"], "running");
                assert!(status["data"].get("progress").is_none());
                assert_eq!(restore["data"]["status"], "completed");
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        api(&app, "GET", "admin/backups/permanent", None, jwt)
            .await
            .1["data"]["status"],
        "running"
    );
    assert_eq!(
        *removed.lock().unwrap(),
        ["/fixture/part-1", "/fixture/part-2"]
    );
    assert_eq!(
        api(&app, "GET", "admin/backups/blocked", None, jwt).await.1["data"]["status"],
        "running"
    );
    let postponed: bool = sqlx::query_scalar(
        "SELECT check_at>unixepoch() FROM backup_recovery WHERE record_id='blocked'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(postponed);
    worker.abort();
    server.abort();
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn panel_restore_downloads_ordered_parts_and_installs_the_verified_snapshot() {
    use flate2::{Compression, write::GzEncoder};
    use sha2::{Digest, Sha256};
    let (dir, app, db) = fixture().await;
    let live = dir.path().join("app.sqlite");
    let key = live.with_added_extension("session-key");
    let store = easyapi::Store::open(&live).await.unwrap();
    let token = login(&app, "a").await;
    let jwt = token["access_token"].as_str();
    let path = dir.path().join("before.sqlite");
    // Build the actual historical schema. Dropping columns from a newer database
    // leaves newer triggers, constraints and migration checksums behind.
    let historical = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.migrations.to_mut().retain(|m| m.version <= 344);
    migrator.run(&historical).await.unwrap();
    let anchor: Vec<u8> =
        sqlx::query_scalar("SELECT fingerprint FROM session_key_anchor WHERE singleton=1")
            .fetch_one(&db)
            .await
            .unwrap();
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id='a'")
        .fetch_one(&db)
        .await
        .unwrap();
    let mut old = historical.begin().await.unwrap();
    sqlx::query("INSERT INTO session_key_anchor(singleton,fingerprint) VALUES(1,?)")
        .bind(anchor)
        .execute(&mut *old)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users(id,email,password_hash,role) VALUES('a','a@example.test',?,'admin')",
    )
    .bind(hash)
    .execute(&mut *old)
    .await
    .unwrap();
    store.import_backup_record(&mut old,br#"{"id":"restore-me","backup_type":"sqlite","status":"running","monthly_archive":{"dates":["2026-10-31"],"retain_count":0}}"#).await.unwrap();
    old.commit().await.unwrap();
    historical.close().await;
    let mut compressed = GzEncoder::new(Vec::new(), Compression::fast());
    std::io::copy(&mut std::fs::File::open(path).unwrap(), &mut compressed).unwrap();
    let archive = compressed.finish().unwrap();
    let halves = archive.split_at(archive.len() / 2);
    let parts = [halves.0.to_vec(), halves.1.to_vec()];
    let mut manifest = vec![];
    for (n, p) in parts.iter().enumerate().rev() {
        manifest.push(json!({"index":n+1,"s3_key":format!("part-{n}"),"size_bytes":p.len(),"sha256":hex::encode(Sha256::digest(p))}));
    }
    let mut tx = db.begin().await.unwrap();
    for id in ["restore-me", "corrupt"] {
        let mut row = json!({"id":id,"backup_type":"sqlite","status":"completed","size_bytes":archive.len(),"parts":manifest});
        if id == "corrupt" {
            row["parts"][0]["sha256"] = "00".repeat(32).into();
        }
        store
            .import_backup_record(&mut tx, &serde_json::to_vec(&row).unwrap())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let mock = Router::new().fallback(move |method: Method, uri: Uri| {
        let data = parts[match uri.path() {
            "/fixture/part-0" => 0,
            "/fixture/part-1" => 1,
            _ => panic!("unexpected object"),
        }]
        .clone();
        async move {
            assert_eq!(method, Method::GET);
            Bytes::from(data)
        }
    });
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let cfg = json!({"endpoint":endpoint,"bucket":"fixture","access_key_id":"fixture-id","secret_access_key":"fixture-secret","force_path_style":true});
    assert_eq!(
        api(&app, "PUT", "admin/backups/s3-config", Some(cfg), jwt)
            .await
            .0,
        200
    );
    let good = "admin/backups/restore-me/restore";
    let proof = json!({"password":"test-password-only"});
    assert_eq!(
        api(&app, "POST", good, Some(json!({"password":"wrong"})), jwt)
            .await
            .0,
        400
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "POST", good, Some(proof.clone()), jwt).await.0,
        403
    );
    sqlx::query("UPDATE panel_settings SET step_up_enabled=0,site_name='after-snapshot'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "POST",
            "admin/backups/corrupt/restore",
            Some(proof.clone()),
            jwt
        )
        .await
        .0,
        202
    );
    tokio::time::timeout(std::time::Duration::from_secs(20),async {
        loop{
            if api(&app,"GET","admin/backups/corrupt",None,jwt).await.1["data"]["restore_status"]=="failed"{break;}
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }).await.unwrap();
    let (status, pending) = api(&app, "POST", good, Some(proof), jwt).await;
    assert_eq!(status, 202);
    assert_eq!(pending["data"]["restore_status"], "running");
    let watch_failure = async {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let (code, record) = api(&app, "GET", "admin/backups/restore-me", None, jwt).await;
            assert_eq!(code, 200);
            assert_ne!(record["data"]["restore_status"], "failed");
        }
    };
    tokio::select! {
        _ = store.wait_for_backup_cutover() => (),
        _ = watch_failure => unreachable!(),
        _ = tokio::time::sleep(std::time::Duration::from_secs(90)) => panic!("restore timed out"),
    }
    let before: String = sqlx::query_scalar("SELECT site_name FROM panel_settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(before, "after-snapshot");
    assert_eq!(
        api(&app, "DELETE", "admin/backups/restore-me", None, jwt)
            .await
            .0,
        409
    );
    assert_eq!(
        api(
            &app,
            "POST",
            good,
            Some(json!({"password":"test-password-only"})),
            jwt
        )
        .await
        .1["reason"],
        "RESTORE_IN_PROGRESS"
    );
    drop(app);
    drop(store);
    db.close().await;
    let _guard = easyapi::backup::enter_service(&live, Some(&key)).unwrap();
    let db =
        sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&live))
            .await
            .unwrap();
    let after: String = sqlx::query_scalar("SELECT site_name FROM panel_settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_ne!(after, before);
    for query in [
        "SELECT count(*) FROM auth_sessions",
        "SELECT count(*) FROM backup_restore",
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(query)
                .fetch_one(&db)
                .await
                .unwrap(),
            0
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM backup_records WHERE id='restore-me'")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    let restarted = easyapi::router(
        easyapi::Store::open_with_key(&live, Some(&key))
            .await
            .unwrap(),
    );
    assert_eq!(
        api(&restarted, "GET", "admin/backups/restore-me", None, jwt)
            .await
            .0,
        401
    );
    let new_login = login(&restarted, "a").await;
    let (_, detail) = api(
        &restarted,
        "GET",
        "admin/backups/restore-me",
        None,
        new_login["access_token"].as_str(),
    )
    .await;
    assert_eq!(detail["data"]["restore_status"], "completed");
    assert_eq!(detail["data"]["monthly_archive"]["retain_count"], 0);
    assert!(detail["data"]["restored_at"].is_string());
    server.abort();
}
