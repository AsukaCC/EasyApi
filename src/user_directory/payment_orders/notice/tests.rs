use super::*;
use serde_json::json;

#[tokio::test]
async fn subscription_template_uses_active_term_and_local_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    let doc = json!({"id":"ord","user_id":"u","user_email":"buyer@example.test","subscription_group_id":"g","subscription_days":30});
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('u','buyer@example.test','synthetic','user');
        INSERT INTO groups(id,name) VALUES('g','Plan');
        INSERT INTO notification_email_locales VALUES('notification_email_locale:user:u','zh-CN');").execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO notification_email_templates VALUES('notification_email_template:subscription.purchase_success:zh',?)")
        .bind(json!({"subject":"{{subscription_group}}","html":"{{subscription_days}}|{{expiry_time}}"}).to_string()).execute(&store.0).await.unwrap();
    let event = Event::Subscription(chrono_tz::Asia::Shanghai);
    for html in ["30|", "30|2100-01-01 08:00"] {
        let message = message(&store, &doc, event, "buyer@example.test")
            .await
            .unwrap();
        assert_eq!(message, ("Plan".into(), html.into()));
        if html == "30|" {
            sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('s','u','g',1,4102444800000000)")
                .execute(&store.0).await.unwrap();
        }
    }
}

#[tokio::test]
async fn recharge_uses_saved_template_and_skips_imported_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    let event = Event::Recharge;
    let doc = json!({"id":"ord","user_id":"u","user_email":"buyer@example.test","user_name":"<Buyer>",
        "amount":12,"base_points":10,"bonus_points":2,"credited_points":12,"principal_amount":10.25});
    sqlx::query("INSERT INTO notification_email_templates(name,value) VALUES('notification_email_template:balance.recharge_success:en',?)")
        .bind(json!({"subject":"Received {{credited_points}}","html":"<p>{{recipient_name}} {{principal_amount_cny}} {{order_id}}</p>"}).to_string())
        .execute(&store.0).await.unwrap();
    sqlx::query(
        "INSERT INTO notification_email_locales VALUES('notification_email_locale:user:u','en')",
    )
    .execute(&store.0)
    .await
    .unwrap();
    let (subject, html) = message(&store, &doc, event, "buyer@example.test")
        .await
        .unwrap();
    assert_eq!(subject, "Received 12.00");
    assert_eq!(html, "<p>&lt;Buyer&gt; 10.25 ord</p>");
    sqlx::query("INSERT INTO notification_email_templates VALUES('notification_email_template:balance.recharge_success:zh',?)")
        .bind(json!({"subject":"到账 {{credited_points}}","html":"<p>{{order_id}}</p>"}).to_string())
        .execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','Buyer@example.test','unused','user')")
        .execute(&store.0).await.unwrap();
    let mut conn = store.0.acquire().await.unwrap();
    assert!(
        Store::remember_mail_locale(&mut conn, "u", "cn")
            .await
            .unwrap()
    );
    assert!(
        !Store::remember_mail_locale(&mut conn, "u", "zh-CN")
            .await
            .unwrap()
    );
    drop(conn);
    for remove_user_key in [false, true] {
        if remove_user_key {
            sqlx::query("DELETE FROM notification_email_locales WHERE name='notification_email_locale:user:u'")
                .execute(&store.0).await.unwrap();
        }
        let (subject, _) = message(&store, &doc, event, "buyer@example.test")
            .await
            .unwrap();
        assert_eq!(subject, "到账 12.00");
    }
    let keys = Candidate::payment("ord", "buyer@example.test", event.name());
    assert!(
        keys.old_delivery
            .ends_with(&hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
                b"buyer@example.test"
            )))
    );
    for key in [&keys.old_delivery, &keys.delivery] {
        sqlx::query("INSERT INTO notification_email_history VALUES(?,'already sent')")
            .bind(key)
            .execute(&store.0)
            .await
            .unwrap();
        // No SMTP configured: a successful return requires suppression before delivery.
        send(&store, &doc, event).await.unwrap();
        sqlx::query("DELETE FROM notification_email_history WHERE name=?")
            .bind(key)
            .execute(&store.0)
            .await
            .unwrap();
    }
}
