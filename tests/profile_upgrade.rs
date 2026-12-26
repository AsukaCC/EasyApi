//! Exercise the actual migration boundary without any production credentials or snapshots.
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};

#[tokio::test]
async fn v476_profile_upgrade_drops_images_and_passkeys_but_keeps_factors_and_owners() {
    let dir = tempfile::tempdir().unwrap();
    let db = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(dir.path().join("profile.sqlite"))
            .create_if_missing(true)
            .foreign_keys(true),
    )
    .await
    .unwrap();
    let mut previous = sqlx::migrate!("./migrations");
    previous.migrations.to_mut().retain(|m| m.version <= 476);
    previous.run(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO users(id,email,password_hash,role,totp_enabled)
            VALUES('fixture','fixture@example.test','','user',1);
        INSERT INTO totp_factors(user_id,sealed,last_step) VALUES('fixture',zeroblob(48),42);
        INSERT INTO user_avatars(user_id,storage_provider,url)
            VALUES('fixture','remote','https://images.example.test/old');
        INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash)
            VALUES('archived','fixture','oidc','old',2,zeroblob(32),zeroblob(32));
        INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject,metadata)
            VALUES('bound','fixture','google','google','fixture-sub','{"avatar":"old","avatarUrl":"old","avatar_url":"old","picture":"old","suggested_avatar_url":"old","headimgurl":"old","email":"fixture@example.test"}');
        UPDATE panel_settings SET passkey_enabled=1,totp_enabled=0;
    "#).execute(&db).await.unwrap();
    let latest = sqlx::migrate!("./migrations");
    latest.run(&db).await.unwrap();
    latest.run(&db).await.unwrap();
    let fields:i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_schema s JOIN pragma_table_info(s.name) f
          WHERE s.type='table' AND (s.name LIKE '%avatar%' OR f.name LIKE '%avatar%'
          OR s.name LIKE 'passkey_%' OR (s.name='panel_settings' AND f.name IN ('totp_enabled','passkey_enabled')))")
        .fetch_one(&db).await.unwrap();
    assert_eq!(fields, 0);
    let retained:(i64,i64,i64,String) = sqlx::query_as("SELECT u.totp_enabled,t.last_step,
        (SELECT COUNT(*) FROM profile_identity_sources WHERE user_id=u.id),e.metadata FROM users u
        JOIN totp_factors t ON t.user_id=u.id JOIN email_oauth_identities e ON e.user_id=u.id WHERE u.id='fixture' AND e.provider_subject='fixture-sub'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(
        retained,
        (1, 42, 1, r#"{"email":"fixture@example.test"}"#.to_owned())
    );
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&db)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
            .fetch_one(&db)
            .await
            .unwrap(),
        "ok"
    );
}
