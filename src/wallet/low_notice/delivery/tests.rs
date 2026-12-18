use super::*;

#[tokio::test]
async fn pending_recipient_and_history_are_rechecked_before_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state")).await.unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('member','primary@example.test','unused','user');
        UPDATE panel_settings SET balance_low_notify_enabled=1;
        UPDATE smtp_settings SET host='localhost';
        UPDATE user_directory_profiles SET notify_enabled=1,notice_emails='[{\"email\":\"alerts@example.test\",\"verified\":true,\"disabled\":false}]' WHERE user_id='member';
        INSERT INTO balance_low_alerts(user_id,reminder_day,recipient,recipient_key,balance,threshold,recharge_url) VALUES('member','2026-01-01','alerts@example.test','alerts@example.test','0.50','1.00','');")
        .execute(&store.0).await.unwrap();
    let job = claim(&store).await.unwrap().unwrap();
    assert!(claim(&store).await.unwrap().is_none());
    let keys = job.keys();
    assert!(job.current(&store, &keys).await.unwrap().is_some());
    sqlx::query("INSERT INTO notification_email_history VALUES(?,'unsubscribed')")
        .bind(&keys.old_preference)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(job.current(&store, &keys).await.unwrap().is_none());
    sqlx::query("INSERT INTO notification_email_history VALUES(?,'')")
        .bind(&keys.preference)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(job.current(&store, &keys).await.unwrap().is_some());
    sqlx::query("INSERT INTO notification_email_history VALUES(?,'')")
        .bind(&keys.old_delivery)
        .execute(&store.0)
        .await
        .unwrap();
    assert!(job.current(&store, &keys).await.unwrap().is_none());
    sqlx::query("DELETE FROM notification_email_history WHERE name=?")
        .bind(&keys.old_delivery)
        .execute(&store.0)
        .await
        .unwrap();
    sqlx::query("UPDATE user_directory_profiles SET notice_emails='[\"alerts@example.test\"]' WHERE user_id='member'").execute(&store.0).await.unwrap();
    assert!(job.current(&store, &keys).await.unwrap().is_none());
    job.accepted(&store, &keys).await.unwrap();
    assert!(claim(&store).await.unwrap().is_none());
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
