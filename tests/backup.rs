use easyapi::{Store, backup};
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};
use std::fs;

async fn add_pending_authorizations(db: &SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO passkey_registrations(digest,user_id,envelope) VALUES(randomblob(32),'a',randomblob(64));
         INSERT INTO wechat_oauth_pending(session_digest,browser_digest,envelope,expires_at) VALUES(randomblob(32),randomblob(32),randomblob(64),unixepoch()+900);
         INSERT INTO signup_verification_codes(address_key,code_mac,issued_us) VALUES(randomblob(32),randomblob(32),unixepoch()*1000000);
         INSERT INTO notify_email_codes(address_key,code_mac,issued_us) VALUES(randomblob(32),randomblob(32),unixepoch()*1000000);
         INSERT INTO passkey_login_challenges(digest,envelope) VALUES(randomblob(32),randomblob(64));
         INSERT INTO gemini_oauth_sessions(session_id,envelope,expires_at) VALUES('fixture',randomblob(64),unixepoch()+1800);
         INSERT INTO grok_oauth_sessions(session_id,owner_id,envelope,expires_at) VALUES('fixture','a',randomblob(64),unixepoch()+1800);
         INSERT INTO antigravity_oauth_sessions(session_id,envelope,expires_at) VALUES('fixture',randomblob(64),unixepoch()+1800);"
    ).execute(db).await.unwrap();
}

async fn pending_authorizations(db: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT (SELECT count(*) FROM passkey_registrations) + (SELECT count(*) FROM passkey_login_challenges)
        + (SELECT count(*) FROM gemini_oauth_sessions) + (SELECT count(*) FROM antigravity_oauth_sessions) + (SELECT count(*) FROM grok_oauth_sessions)
        + (SELECT count(*) FROM wechat_oauth_pending) + (SELECT count(*) FROM signup_verification_codes) + (SELECT count(*) FROM notify_email_codes)")
        .fetch_one(db).await.unwrap()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn interrupt_cli_restore(target: &std::path::Path, key: &std::path::Path) {
    use std::{
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
        time::Duration,
    };

    let mut child = Command::new(env!("CARGO_BIN_EXE_easyapi"))
        .arg("restore")
        .arg("/dev/stdin")
        .arg(target)
        .env("EASYAPI_SIGNING_KEY_FILE", key)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    // Keep the archive open mid-header so the process cannot finish before interruption.
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(&[0x1f, 0x8b])
        .unwrap();
    let staging = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            assert!(child.try_wait().unwrap().is_none());
            for entry in fs::read_dir(target.parent().unwrap()).unwrap() {
                let entry = entry.unwrap();
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".easyapi-restore-")
                    && fs::read_dir(entry.path()).unwrap().next().is_some()
                {
                    return entry.path();
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    let staging = staging.expect("CLI created private restore workspace");
    assert_eq!(staging.metadata().unwrap().permissions().mode() & 0o077, 0);
    assert!(!target.try_exists().unwrap());
}

#[tokio::test]
async fn wal_snapshot_restores_to_new_dir_and_drops_old_sessions() {
    let tmp = tempfile::tempdir().unwrap();
    let live = tmp.path().join("easyapi.sqlite");
    let _store = Store::open(&live).await.unwrap();
    let key = live.with_added_extension("session-key");
    let db = SqlitePool::connect_with(SqliteConnectOptions::new().filename(&live))
        .await
        .unwrap();
    sqlx::query("INSERT INTO installation(singleton) VALUES(1)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('a','a@example.test','unused','admin')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO auth_sessions(sid,user_id,token_version,refresh_hash,refresh_expires) VALUES('s','a',0,zeroblob(32),unixepoch()+600)").execute(&db).await.unwrap();
    sqlx::query("UPDATE panel_settings SET site_name='Before'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql("UPDATE wallet_balances SET recharge_balance='12.00000001',bonus_balance='0.12345678' WHERE user_id='a';
        INSERT INTO groups(id,name,platform) VALUES('g','fixture group','openai');
        INSERT INTO user_allowed_groups(user_id,group_id) VALUES('a','g');")
        .execute(&db).await.unwrap();
    let snapshot = tmp.path().join("snapshot.sqlite");
    sqlx::query("INSERT INTO pending_email_registrations(session_digest,browser_digest,provider,subject,email,metadata,redirect,frontend_callback,expires_at) VALUES(randomblob(32),randomblob(32),'google','fixture','new@example.test','{}','/dashboard','/auth/oauth/callback',unixepoch()+900)")
        .execute(&db).await.unwrap();
    add_pending_authorizations(&db).await;
    sqlx::query("INSERT INTO passkey_credentials(id,user_id,lookup,name,envelope,backup) VALUES('fixture','a',randomblob(32),'device',randomblob(64),0)")
        .execute(&db).await.unwrap();
    backup::snapshot(&live, &snapshot, &key).await.unwrap();
    let archived = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(&snapshot)
            .read_only(true),
    )
    .await
    .unwrap();
    let count_pending =
        || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM pending_email_registrations");
    assert_eq!(count_pending().fetch_one(&archived).await.unwrap(), 0);
    assert_eq!(pending_authorizations(&archived).await, 0);
    archived.close().await;
    assert_eq!(pending_authorizations(&db).await, 8);
    assert_eq!(count_pending().fetch_one(&db).await.unwrap(), 1);
    assert!(backup::snapshot(&live, &snapshot, &key).await.is_err());
    sqlx::query("UPDATE panel_settings SET site_name='After'")
        .execute(&db)
        .await
        .unwrap();
    let restored = tmp.path().join("recovered");
    assert!(backup::restore(&snapshot, tmp.path(), &key).await.is_err());
    let wrong = tmp.path().join("other.sqlite");
    drop(Store::open(&wrong).await.unwrap());
    assert!(
        backup::restore(
            &snapshot,
            &restored,
            &wrong.with_added_extension("session-key")
        )
        .await
        .is_err()
    );
    assert!(!restored.exists());
    // A same-schema snapshot created before transient authorization cleanup.
    let prior = SqlitePool::connect_with(SqliteConnectOptions::new().filename(&snapshot))
        .await
        .unwrap();
    add_pending_authorizations(&prior).await;
    prior.close().await;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    interrupt_cli_restore(&restored, &key).await;
    // Only one attempt may publish, including when both have already verified the input.
    let (first, second) = tokio::join!(
        backup::restore(&snapshot, &restored, &key),
        backup::restore(&snapshot, &restored, &key)
    );
    let rejected = match (first, second) {
        (Ok(()), Err(err)) | (Err(err), Ok(())) => err,
        _ => panic!("expected exactly one published restore"),
    };
    let conflict = rejected.to_string();
    assert!(
        conflict.contains("destination already exists")
            || conflict.contains("destination must be new")
            || conflict.contains("restore requires a new data directory")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(restored.metadata().unwrap().permissions().mode() & 0o077, 0);
    }

    let new = restored.join("easyapi.sqlite");
    drop(Store::open_with_key(&new, Some(&key)).await.unwrap());
    let out = SqlitePool::connect_with(SqliteConnectOptions::new().filename(new))
        .await
        .unwrap();
    let saved:(String,i64,i64,i64)=sqlx::query_as("SELECT site_name,(SELECT COUNT(*) FROM auth_sessions),(SELECT COUNT(*) FROM users),(SELECT COUNT(*) FROM installation) FROM panel_settings").fetch_one(&out).await.unwrap();
    let wallet_and_access: (String,String,String,String) = sqlx::query_as(
        "SELECT w.recharge_balance,w.bonus_balance,u.role,g.group_id FROM users u
         JOIN wallet_balances w ON w.user_id=u.id JOIN user_allowed_groups g ON g.user_id=u.id WHERE u.id='a'"
    ).fetch_one(&out).await.unwrap();
    assert_eq!(
        wallet_and_access,
        (
            "12.00000001".into(),
            "0.12345678".into(),
            "admin".into(),
            "g".into()
        )
    );
    assert_eq!(saved, ("Before".into(), 0, 1, 1));
    assert_eq!(count_pending().fetch_one(&out).await.unwrap(), 0);
    assert_eq!(pending_authorizations(&out).await, 0);
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT id FROM passkey_credentials WHERE user_id='a'")
            .fetch_one(&out)
            .await
            .unwrap(),
        "fixture"
    );
    let current: (String, i64) =
        sqlx::query_as("SELECT site_name,(SELECT COUNT(*) FROM auth_sessions) FROM panel_settings")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(current, ("After".into(), 1));
    assert!(backup::restore(&snapshot, &restored, &key).await.is_err());
    fs::write(&snapshot, b"invalid snapshot").unwrap();
    let bad = tmp.path().join("bad-recovery");
    assert!(backup::restore(&snapshot, &bad, &key).await.is_err());
    assert!(!bad.exists());
}

#[tokio::test]
async fn gzip_snapshot_restore_validates_the_trailer_and_only_publishes_a_complete_database() {
    use flate2::{Compression, write::GzEncoder};
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.sqlite");
    let _store = Store::open(&live).await.unwrap();
    let key = live.with_added_extension("session-key");
    let raw = dir.path().join("snapshot.sqlite");
    backup::snapshot(&live, &raw, &key).await.unwrap();
    let compressed = dir.path().join("download");
    let mut gz = GzEncoder::new(
        std::fs::File::create(&compressed).unwrap(),
        Compression::default(),
    );
    std::io::copy(&mut std::fs::File::open(raw).unwrap(), &mut gz).unwrap();
    let archive = gz.finish().unwrap();
    let size = archive.metadata().unwrap().len();
    let target = dir.path().join("restored");
    backup::restore(&compressed, &target, &key).await.unwrap();
    drop(
        Store::open_with_key(&target.join("easyapi.sqlite"), Some(&key))
            .await
            .unwrap(),
    );
    archive.set_len(size - 1).unwrap();
    let invalid = dir.path().join("partial");
    assert!(backup::restore(&compressed, &invalid, &key).await.is_err());
    assert!(!invalid.exists());
}
