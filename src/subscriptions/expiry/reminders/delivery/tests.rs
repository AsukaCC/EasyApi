use super::*;

#[tokio::test]
async fn claimed_reminder_rechecks_preferences_and_records_acceptance_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    sqlx::raw_sql("UPDATE smtp_settings SET host='localhost'; INSERT INTO users(id,email,password_hash,role) VALUES('u','member@example.test','unused','user');
        INSERT INTO groups(id,name) VALUES('g','Plan');
        INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('term','u','g',1,(unixepoch()+3600)*1000000);").execute(&store.0).await.unwrap();
    super::super::enqueue(&store, crate::subscriptions::expiry::now_us())
        .await
        .unwrap();
    let job = claim(&store).await.unwrap().unwrap();
    assert!(claim(&store).await.unwrap().is_none());
    let keys = job.keys();
    assert!(job.current(&store, &keys).await.unwrap().is_some());
    sqlx::query("INSERT INTO notification_email_history VALUES(?,'unsubscribed')")
        .bind(&keys.preference)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(job.current(&store, &keys).await.unwrap().is_none());
    sqlx::query("DELETE FROM notification_email_history")
        .execute(&store.0)
        .await
        .unwrap();
    job.accepted(&store, &keys).await.unwrap();
    assert!(claim(&store).await.unwrap().is_none());
    assert!(job.current(&store, &keys).await.unwrap().is_none());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM notification_email_history WHERE name=?"
        )
        .bind(&keys.delivery)
        .fetch_one(&store.0)
        .await
        .unwrap(),
        1
    );
}
