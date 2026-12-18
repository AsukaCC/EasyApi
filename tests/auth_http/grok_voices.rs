use super::*;
#[tokio::test]
async fn restored_voice_charge_blocks_insert_and_late_upstream_id() {
    let (dir, _, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let (_, tag) = store
        .grok_voice_billing_tag("grok_audio:fixture-voice-id")
        .unwrap();
    sqlx::raw_sql("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('acc','fixture','grok','apikey');
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k','b','fixture','{}','then','then','then');").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO legacy_grok_voice_charges VALUES('k',?,'http',1,0,0,NULL)")
        .bind(&tag)
        .execute(&db)
        .await
        .unwrap();
    let insert = "INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state) VALUES('test','b','k','acc',?,zeroblob(32),1,'fixture',1,1,0,0,'UTC','0',7,'sending')";
    let failed = sqlx::query(insert)
        .bind(&tag)
        .execute(&db)
        .await
        .unwrap_err();
    assert_eq!(
        failed.as_database_error().unwrap().message(),
        "historical voice billing identity already recorded"
    );
    let new_tag = vec![1u8; 32];
    sqlx::query(insert)
        .bind(&new_tag)
        .execute(&db)
        .await
        .unwrap();
    let failed = sqlx::query("UPDATE message_calls SET request_tag=? WHERE id='test'")
        .bind(tag)
        .execute(&db)
        .await
        .unwrap_err();
    assert_eq!(
        failed.as_database_error().unwrap().message(),
        "historical voice billing identity already recorded"
    );
    let saved: Vec<u8> =
        sqlx::query_scalar("SELECT request_tag FROM message_calls WHERE id='test'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(saved, new_tag);
}

#[tokio::test]
async fn archived_voice_library() {
    crate::archived_gateway::removed(
        "GET",
        &[
            "/v1/custom-voices",
            "/custom-voices",
            "/v1/custom-voices/id/audio",
            "/custom-voices/id/audio",
        ],
    )
    .await;
}
