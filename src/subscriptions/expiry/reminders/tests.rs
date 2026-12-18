use super::*;
use crate::Store;

#[tokio::test]
async fn imported_history_suppresses_delivery_under_either_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    sqlx::raw_sql("UPDATE smtp_settings SET host='localhost';
       INSERT INTO users(id,email,password_hash,role) VALUES('u','Member@example.test','unused','user');
       INSERT INTO groups(id,name) VALUES('g','Group');
       INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('s01','u','g',1,86400000000);").execute(&store.0).await.unwrap();
    const OLD_PREF: &str = "notification_email_preference:subscription.expiry_reminder:8ba467122dd52d3a2aa3c4ed5ffd1b865c507e00c6ffbe9b955cfc9c0f699072";
    const PREF: &str = "notification_email_preference:v2:e087b0ed6846a900552b76694fc9d73fefd00dfa73f124f523b2e945ddea1ee5";
    for (key, value, expected) in [
        (OLD_PREF, " Unsubscribed\t", 0),
        (PREF, "", 1),
        (
            "notification_email_delivery:v2:7f2687c7e1b085b9a4e030a953c8b393050959a469389b0b12f4e0a4b6279313",
            "",
            0,
        ),
        (
            "notification_email_delivery:subscription.expiry_reminder:user_subscription:s01:8ba467122dd52d3a2aa3c4ed5ffd1b865c507e00c6ffbe9b955cfc9c0f699072:1d",
            "2025-01-01T00:00:00Z",
            0,
        ),
    ] {
        sqlx::query("INSERT INTO notification_email_history VALUES(?,?)")
            .bind(key)
            .bind(value)
            .execute(&store.0)
            .await
            .unwrap();
        assert_eq!(enqueue(&store, 1).await.unwrap(), expected);
        sqlx::query("DELETE FROM subscription_expiry_reminders")
            .execute(&store.0)
            .await
            .unwrap();
        if key.starts_with("notification_email_delivery:") {
            sqlx::query("DELETE FROM notification_email_history WHERE name=?")
                .bind(key)
                .execute(&store.0)
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn scan_obeys_switch_smtp_exact_windows_and_recipient_identity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open(&path).await.unwrap();
    let now = 10 * DAY_US;
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','Member@example.test','unused','user')")
        .execute(&store.0).await.unwrap();
    for (i, remaining) in [
        0,
        1,
        DAY_US,
        DAY_US + 1,
        2 * DAY_US,
        2 * DAY_US + 1,
        3 * DAY_US,
        3 * DAY_US + 1,
        6 * DAY_US,
        6 * DAY_US + 1,
        7 * DAY_US,
        7 * DAY_US + 1,
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("s{i:02}");
        sqlx::query("INSERT INTO groups(id,name) VALUES(?1,?1)")
            .bind(&id)
            .execute(&store.0)
            .await
            .unwrap();
        sqlx::query("INSERT INTO user_subscriptions(id,group_id,user_id,starts_at_us,expires_at_us) VALUES(?1,?1,'u',1,?2)")
            .bind(id).bind(now+remaining).execute(&store.0).await.unwrap();
    }
    assert_eq!(enqueue(&store, now).await.unwrap(), 0);
    sqlx::raw_sql("UPDATE smtp_settings SET host='localhost'; UPDATE panel_settings SET subscription_expiry_notify_enabled=0").execute(&store.0).await.unwrap();
    assert_eq!(enqueue(&store, now).await.unwrap(), 0);
    sqlx::query("UPDATE panel_settings SET subscription_expiry_notify_enabled=1")
        .execute(&store.0)
        .await
        .unwrap();
    let (first, second) = tokio::join!(enqueue(&store, now), enqueue(&store, now));
    assert_eq!(first.unwrap() + second.unwrap(), 6);
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT subscription_id,days FROM subscription_expiry_reminders ORDER BY subscription_id",
    )
    .fetch_all(&store.0)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("s01".into(), 1),
            ("s02".into(), 1),
            ("s05".into(), 3),
            ("s06".into(), 3),
            ("s09".into(), 7),
            ("s10".into(), 7)
        ]
    );
    drop(store);
    let store = Store::open(&path).await.unwrap();
    sqlx::query("UPDATE users SET email='member@example.test' WHERE id='u'")
        .execute(&store.0)
        .await
        .unwrap();
    assert_eq!(enqueue(&store, now).await.unwrap(), 0);
    sqlx::query(
        "UPDATE subscription_expiry_reminders SET delivered_at=1 WHERE subscription_id='s10'",
    )
    .execute(&store.0)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE user_subscriptions SET status='expired' WHERE id='s01';
        UPDATE groups SET deleted_at=1 WHERE id='s02';
        UPDATE users SET email='second@example.test' WHERE id='u'",
    )
    .execute(&store.0)
    .await
    .unwrap();
    assert_eq!(enqueue(&store, now).await.unwrap(), 4);
    sqlx::query("UPDATE users SET deleted_at=1 WHERE id='u'")
        .execute(&store.0)
        .await
        .unwrap();
    assert_eq!(enqueue(&store, now).await.unwrap(), 0);
    let remaining: Vec<(String, Option<i64>)> =
        sqlx::query_as("SELECT subscription_id,delivered_at FROM subscription_expiry_reminders")
            .fetch_all(&store.0)
            .await
            .unwrap();
    assert_eq!(remaining, [("s10".into(), Some(1))]);
}
