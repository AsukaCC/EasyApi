use super::*;

#[tokio::test]
async fn subscription_gates_preserve_disabled_unknown_and_admin_scope() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let a = a["access_token"].as_str();
    let b = login(&app, "b").await;
    let b = b["access_token"].as_str();
    let admin = "admin/subscriptions/pending";
    assert_eq!(api(&app, "GET", admin, None, a).await.0, 423);
    admin_compliance::acknowledge_fixture(&app, a).await;
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'s',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'s',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'s',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'s',0,0,0,0);
        INSERT INTO legacy_payment_config VALUES(1,'s','{"subscription_enabled":" Off "}','',0,0);
        INSERT INTO legacy_payment_access_policy VALUES(1,'s',0);
        INSERT INTO legacy_pending_manifest VALUES(1,'s',2,2,0,0,0);
        INSERT INTO legacy_reset_card_manifest VALUES(1,'other',0,0,0,0,0,0);
        INSERT INTO groups(id,name) VALUES('q','Queue');
        INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,expected_activation_us,created_at_us,updated_at_us) VALUES('first','b','q','openai',1,'manual','PENDING',5,2,3),('last','a','q','openai',2,'manual','PENDING',NULL,1,1);"#).execute(&db).await.unwrap();
    let read = |path, token| api(&app, "GET", path, None, token);
    assert_eq!(
        read("settings/public", None).await.1["data"]["subscription_enabled"],
        false
    );
    assert_eq!(read("subscriptions", b).await.0, 404);
    for path in ["subscriptions/progress", "subscriptions/summary"] {
        assert_eq!(read(path, b).await.0, 404);
        assert_eq!(read(path, a).await.0, 503);
    }
    assert_eq!(read("subscriptions", a).await.0, 503);
    assert_eq!(
        read("subscriptions/pending", a).await.1["data"][0]["id"],
        "last"
    );
    let (s, page) = read(admin, a).await;
    assert_eq!(s, 200);
    let ids: Vec<_> = page["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["id"])
        .collect();
    assert_eq!(ids, ["first", "last"]);
    let (_, page) = read(
        "admin/subscriptions/pending?platform=%20OPENAI&group_id=q&user_id=b%20",
        a,
    )
    .await;
    assert_eq!(page["data"].as_array().unwrap().len(), 1);
    assert_eq!(page["data"][0]["id"], "first");
    sqlx::raw_sql("UPDATE legacy_payment_config SET settings='{}'; UPDATE legacy_payment_access_policy SET admin_only=1; UPDATE legacy_reset_card_manifest SET source_id='s';").execute(&db).await.unwrap();
    assert_eq!(read("subscriptions", b).await.0, 403);
    for path in ["subscriptions/progress", "subscriptions/summary"] {
        assert_eq!(read(path, b).await.0, 403);
    }
    assert_eq!(read("subscriptions/active", a).await.1["data"], json!([]));
    sqlx::query("DELETE FROM legacy_payment_access_policy")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read("subscriptions/pending", b).await.0, 503);
    sqlx::query("UPDATE legacy_pending_manifest SET source_id='other'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(read(admin, a).await.0, 503);
}

#[tokio::test]
async fn original_subscription_lists_scope_both_requests_and_summarize_real_cards() {
    let (_dir, app, db) = fixture().await;
    let b = login(&app, "b").await;
    let token = b["access_token"].as_str();
    for path in ["subscriptions", "subscriptions/pending"] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
    }
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
      INSERT INTO groups(id,name,subscription_type) VALUES('q','Queue','subscription');
      INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,notes,daily_usage) VALUES('mine','b','q',1,5,'admin-private','1.0000000001'),('other','a','q',1,5,'secret','0');
      INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,created_at_us,updated_at_us) VALUES('p','b','q','openai',3,'manual','PENDING',3,3),('p2','a','q','openai',3,'manual','PENDING',2,2);
      INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) SELECT 'c'||key,'mine','b','q',value,1,CASE WHEN key<2 THEN 4102444800000001 ELSE 2 END,'manual','s','batch',key,1,1 FROM json_each('[\"available\",\"available\",\"available\",\"expired\",\"consumed\",\"revoked\"]');").execute(&db).await.unwrap();
    let (status, v) = api(&app, "GET", "subscriptions?user_id=a", None, token).await;
    assert_eq!(status, 200);
    let rows = v["data"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row["id"], "mine");
    assert_eq!(row["status"], "expired");
    assert_eq!(row["group"]["name"], "Queue");
    assert!(row.get("notes").is_none());
    assert_eq!(row["daily_usage_points"].to_string(), "1.0000000001");
    assert_eq!(
        row["reset_cards"],
        json!({"available_count":2,"expired_count":2,"consumed_count":1,"next_expiry_at":"2100-01-01T00:00:00.000001Z","expiry_breakdown":[{"expires_at":"2100-01-01T00:00:00.000001Z","count":2}]})
    );
    let (status, v) = api(&app, "GET", "subscriptions/pending?user_id=a", None, token).await;
    assert_eq!(status, 200);
    let rows = v["data"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], "p");
    for key in [
        "assigned_by",
        "cancelled_at",
        "source_id",
        "forfeited_subscription_ids",
        "expected_activation_at",
    ] {
        assert!(rows[0].get(key).is_none());
    }
    assert_eq!(
        api(&app, "GET", "admin/subscriptions/pending", None, token)
            .await
            .0,
        403
    );
    let saved:(String,i64)=sqlx::query_as("SELECT status,(SELECT count(*) FROM subscription_reset_cards WHERE status='available') FROM user_subscriptions WHERE id='mine'").fetch_one(&db).await.unwrap();
    assert_eq!(saved, ("active".to_owned(), 3));
}
