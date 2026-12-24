use super::*;

const LIST: &str = "payment/orders/my";
const PROVIDERS: &str = "payment/orders/refund-eligible-providers";

#[tokio::test]
async fn legacy_member_requires_evidence_of_backend_mode_even_when_payment_is_visible() {
    let (_dir, app, db) = fixture().await;
    certified(&db).await;
    let user = login(&app, "b").await;
    let token = user["access_token"].as_str();
    for (sql, code) in [
        ("DELETE FROM legacy_payment_access_policy", 503),
        (
            "INSERT INTO legacy_payment_access_policy VALUES(1,'other',0)",
            503,
        ),
        (
            "UPDATE legacy_payment_access_policy SET source_id='src',admin_only=1",
            403,
        ),
        ("UPDATE legacy_payment_access_policy SET admin_only=0", 200),
    ] {
        sqlx::query(sql).execute(&db).await.unwrap();
        assert_eq!(api(&app, "GET", LIST, None, token).await.0, code);
    }
}

async fn certified(db: &sqlx::SqlitePool) {
    sqlx::raw_sql(r#"INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
      INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
      INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0); INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
      INSERT INTO legacy_payment_order_manifest VALUES(1,'src',0,0,0,0);
      INSERT INTO legacy_payment_config VALUES(1,'src','{"payment_enabled":"true"}','',0,1);
      INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);"#).execute(db).await.unwrap();
}

#[tokio::test]
async fn refund_directory_distinguishes_empty_missing_and_wrong_source() {
    let (_dir, app, db) = fixture().await;
    certified(&db).await;
    let b = login(&app, "b").await;
    let user = b["access_token"].as_str();
    for change in [
        "SELECT 1",
        "INSERT INTO refund_provider_manifest VALUES(1,'another',0,0)",
        "UPDATE refund_provider_manifest SET source_id='src',providers=1",
    ] {
        sqlx::query(change).execute(&db).await.unwrap();
        let (s, v) = api(&app, "GET", PROVIDERS, None, user).await;
        assert_eq!(
            (s, v["reason"].as_str()),
            (503, Some("REFUND_PROVIDERS_UNAVAILABLE"))
        );
    }
    sqlx::query("UPDATE refund_provider_manifest SET providers=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        api(&app, "GET", PROVIDERS, None, user).await.1["data"],
        json!({"provider_instance_ids":[],"refund_enabled_provider_instance_ids":[]})
    );
}

#[cfg(feature = "legacy-postgres")]
#[tokio::test]
async fn user_orders_scope_fields_and_racing_admin_member_archives() {
    let (dir, app, db) = fixture().await;
    certified(&db).await;
    let a = login(&app, "a").await;
    let ids = [
        uuid::Uuid::now_v7().to_string(),
        uuid::Uuid::now_v7().to_string(),
    ];
    let uid = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) SELECT ?,?,password_hash,'user' FROM users WHERE id='b'").bind(&uid).bind(format!("{uid}@example.test")).execute(&db).await.unwrap();
    let b = login(&app, &uid).await;
    let (user, admin) = (b["access_token"].as_str(), a["access_token"].as_str());
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let mut tx = db.begin().await.unwrap();
    for (i, id) in ids.iter().enumerate() {
        let doc = json!({"id":id,"user_id":uid,"status":"CANCELLED","order_type":if i==0 {"subscription"}else{"balance"},"payment_type":"card","out_trade_no":"","qr_code":"private","future_private_field":"private","subscription_days":0,"user_notes":"private","__archive_v1":{"source":"src","inventory_status":"NONE","wallet_hold_id":null}});
        store
            .import_payment_history_record(&mut tx, "order", &doc, i as i64 + 1, None)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let url = format!("payment/orders/{}", ids[0]);
    for method in ["GET", "DELETE"] {
        assert_eq!(api(&app, method, &url, None, admin).await.0, 403);
    }
    assert_eq!(
        api(&app, "GET", LIST, None, admin).await.1["data"]["total"],
        0
    );
    let list=api(&app,"GET",&format!("{LIST}?user_id=a&keyword=ignore&order_type=subscription&status=CANCELLED&payment_type=card"),None,user).await.1;
    let detail = api(&app, "GET", &url, None, user).await.1;
    assert_eq!(list["data"]["items"], json!([detail["data"]]));
    assert_eq!(
        detail["data"],
        json!({"id":ids[0],"user_id":uid,"status":"CANCELLED","order_type":"subscription","payment_type":"card","out_trade_no":"","subscription_days":0})
    );
    let second = api(
        &app,
        "GET",
        &format!("{LIST}?page_size=1&page=2"),
        None,
        user,
    )
    .await
    .1;
    assert_eq!(
        (
            second["data"]["pages"].as_i64(),
            &second["data"]["items"][0]
        ),
        (Some(2), &detail["data"])
    );
    let bal_url = format!("payment/orders/{}", ids[1]);
    assert!(
        api(&app, "GET", &bal_url, None, user).await.1["data"]
            .get("subscription_days")
            .is_none()
    );
    let admin_url = format!("admin/{url}");
    let (m, a) = tokio::join!(
        api(&app, "DELETE", &url, None, user),
        api(&app, "DELETE", &admin_url, None, admin)
    );
    assert!(matches!((m.0, a.0), (200, 404 | 409) | (404 | 409, 200)));
    let event: (String, String) =
        sqlx::query_as("SELECT actor_id,operator FROM payment_order_archives")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        event,
        if m.0 == 200 {
            (uid.clone(), format!("user:{uid}"))
        } else {
            ("a".into(), "admin".into())
        }
    );
    assert_eq!(api(&app, "DELETE", &bal_url, None, user).await.0, 200);
    assert_eq!(
        api(&app, "GET", LIST, None, user).await.1["data"]["total"],
        0
    );
    assert_eq!(
        api(&app, "GET", &format!("admin/{bal_url}"), None, admin)
            .await
            .0,
        404
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM payment_order_archives")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn order_history_uses_live_role_and_survives_unconfigured_checkout() {
    let (_dir, app, db) = fixture().await;
    let a = login_only(&app, "a").await;
    let b = login(&app, "b").await;
    let (admin, user) = (a["access_token"].as_str(), b["access_token"].as_str());
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    for (method, path) in [
        ("GET", LIST),
        ("GET", PROVIDERS),
        ("GET", "payment/orders/bad"),
        ("DELETE", "payment/orders/bad"),
        ("POST", "payment/orders/bad/cancel"),
    ] {
        assert_eq!(api(&app, method, path, None, None).await.0, 401);
        let (status, body) = api(&app, method, path, None, user).await;
        match path {
            LIST => {
                assert_eq!(status, 200);
                assert_eq!(body["data"]["total"], 0);
            }
            PROVIDERS => {
                assert_eq!(status, 200);
                assert_eq!(body["data"]["provider_instance_ids"], json!([]));
            }
            _ => {
                assert_eq!(status, 400);
                assert_eq!(body["message"], "Invalid order ID");
            }
        }
    }
    assert_eq!(
        api(&app, "GET", LIST, None, admin).await.1["data"]["total"],
        0
    );
    assert_eq!(
        api(&app, "GET", PROVIDERS, None, admin).await.1["data"],
        json!({"provider_instance_ids":[],"refund_enabled_provider_instance_ids":[]})
    );
    assert_eq!(
        api(&app, "DELETE", "payment/orders/bad", None, admin)
            .await
            .1["message"],
        "Invalid order ID"
    );
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=1")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", LIST, None, user).await.0, 403);
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", LIST, None, user).await.0, 503);
}
