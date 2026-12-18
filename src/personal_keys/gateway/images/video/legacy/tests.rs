use super::*;
use uuid::Uuid;

#[tokio::test]
async fn imported_binding_requires_the_original_account_origin_and_separate_expiries() {
    assert_eq!(
        binding_key("g", "abc"),
        "sticky_session:g:openai:grok-video:44bc2cf5ad770999"
    );
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(&tmp.path().join("db")).await.unwrap();
    let ids: [String; 6] = std::array::from_fn(|_| Uuid::now_v7().to_string());
    let [user, key, group, source, old_account, local_account] = &ids;
    let task = "job:fixture";
    let seed = format!("{user}:{key}:{task}");
    let binding = binding_key(group, &seed);
    let pending = format!("{PENDING}{seed}");
    let claim = format!("{CLAIM}{seed}");
    let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
    let end = now.timestamp_millis() + 60000;
    let mut db = store.0.acquire().await.unwrap();
    assert!(
        store
            .import_grok_video_cache(&mut db, source, &binding, old_account, end)
            .await
            .unwrap()
    );
    assert!(
        !store
            .import_grok_video_cache(&mut db, source, &binding, old_account, end)
            .await
            .unwrap()
    );
    assert!(
        store
            .import_grok_video_cache(&mut db, source, &binding, local_account, end)
            .await
            .is_err()
    );
    let payload = r#"{"original_model":"old-alias","model":"grok-imagine-video","video_resolution":"hd","video_duration_seconds":11}"#;
    store
        .import_grok_video_cache(&mut db, source, &pending, payload, end - 30000)
        .await
        .unwrap();
    assert!(
        read(&mut db, &store, user, key, group, task, now)
            .await
            .is_err()
    );
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','grok','apikey')")
        .bind(local_account).execute(&mut *db).await.unwrap();
    sqlx::query("INSERT INTO account_import_origins(source_id,source_account_id,account_id,payload_tag,outcome) VALUES(?,?,?,zeroblob(32),'{}')")
        .bind(source).bind(old_account).bind(local_account).execute(&mut *db).await.unwrap();
    let job = read(&mut db, &store, user, key, group, task, now)
        .await
        .ok()
        .unwrap();
    assert_eq!(
        (
            &job.account_id,
            job.model.as_str(),
            job.seconds,
            job.resolution.as_str()
        ),
        (local_account, "old-alias", Some(11), "720p")
    );
    assert!(
        read(&mut db, &store, user, group, group, task, now)
            .await
            .is_err()
    );
    let later = chrono::DateTime::from_timestamp_millis(end - 30000).unwrap();
    assert!(
        read(&mut db, &store, user, key, group, task, later)
            .await
            .ok()
            .unwrap()
            .seconds
            .is_none()
    );
    assert!(
        read(
            &mut db,
            &store,
            user,
            key,
            group,
            task,
            chrono::DateTime::from_timestamp_millis(end).unwrap()
        )
        .await
        .is_err()
    );

    let stable = stable_id(task);
    let tag = charge_tag(&store, &stable);
    assert!(
        !claimed(&mut db, &store, &job, task, &tag)
            .await
            .ok()
            .unwrap()
    );
    store
        .import_grok_video_cache(&mut db, source, &claim, "1", end)
        .await
        .unwrap();
    assert!(
        claimed(&mut db, &store, &job, task, &tag)
            .await
            .ok()
            .unwrap()
    );
    sqlx::query("DELETE FROM legacy_grok_video_cache WHERE kind='claim'")
        .execute(&mut *db)
        .await
        .unwrap();
    assert!(
        !claimed(&mut db, &store, &job, task, &tag)
            .await
            .ok()
            .unwrap()
    );
    store
        .import_grok_video_debit(&mut db, key, &stable)
        .await
        .unwrap();
    assert!(
        claimed(&mut db, &store, &job, task, &tag)
            .await
            .ok()
            .unwrap()
    );
}
