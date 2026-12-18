use super::*;
use serde_json::json;

#[test]
fn wxpay_expiry_checks_both_merchant_identifiers_and_origin() {
    let now = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
    let doc = json!({"provider_key":"wxpay","provider_instance_id":"instance","status":"PENDING","expires_at":now,"wallet_only":false,"order_type":"balance",
        "__archive_v1":{"provider_snapshot":{"provider_key":"wxpay","provider_instance_id":"instance","merchant_app_id":"app","merchant_id":"merchant","currency":"CNY"}}});
    assert!(due(&doc, now));
    for key in [
        "merchant_app_id",
        "merchant_id",
        "currency",
        "provider_instance_id",
    ] {
        let mut bad = doc.clone();
        bad["__archive_v1"]["provider_snapshot"][key] = Value::Null;
        assert!(!due(&bad, now));
    }
    let mut migrated = doc;
    migrated["__archive_v1"]["source"] = "legacy".into();
    assert!(due(&migrated, now));
}

#[test]
fn alipay_expiry_requires_the_original_local_application() {
    let now = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
    let mut doc = json!({"provider_key":"alipay","provider_instance_id":"instance","status":"PENDING","expires_at":now,"wallet_only":false,"order_type":"balance",
        "__archive_v1":{"provider_snapshot":{"provider_key":"alipay","provider_instance_id":"instance","merchant_app_id":"app"}}});
    assert!(due(&doc, now));
    doc["__archive_v1"]["source"] = "legacy".into();
    assert!(due(&doc, now));
    doc["__archive_v1"]
        .as_object_mut()
        .unwrap()
        .remove("source");
    doc["__archive_v1"]["provider_snapshot"]["merchant_app_id"] = Value::Null;
    assert!(!due(&doc, now));
}

#[test]
fn easypay_expiry_uses_matching_local_order_snapshot() {
    let now = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
    let mut doc = json!({"status":"PENDING","order_type":"balance","provider_key":"easypay","provider_instance_id":"instance","wallet_only":false,"expires_at":now,
        "__archive_v1":{"provider_snapshot":{"provider_key":"easypay","provider_instance_id":"instance","merchant_id":"merchant"}}});
    assert!(due(&doc, now));
    assert!(!due(&doc, now - chrono::Duration::microseconds(1)));
    doc["__archive_v1"]["source"] = "legacy".into();
    assert!(due(&doc, now));
    doc["__archive_v1"]
        .as_object_mut()
        .unwrap()
        .remove("source");
    doc["__archive_v1"]["provider_snapshot"]["provider_instance_id"] = "different".into();
    assert!(!due(&doc, now));
}

#[tokio::test]
async fn overdue_local_order_expires_once_and_changed_snapshot_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let now = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
    let doc = json!({"id":id,"user_id":uuid::Uuid::now_v7(),"out_trade_no":"sub2_synthetic","status":"PENDING",
        "provider_key":"stripe","payment_type":"stripe","order_type":"balance","expires_at":now,"__archive_v1":{"stripe_intent_form":"amount=100"}});
    let mut tx = store.0.begin().await.unwrap();
    store
        .store_payment_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!due(&doc, now - chrono::Duration::microseconds(1)));
    assert!(due(&doc, now));
    let mut archived = doc.clone();
    archived["__archive_v1"] = Value::Null;
    assert!(!due(&archived, now));
    let mut changed = doc.clone();
    changed["payment_trade_no"] = "pi_synthetic".into();
    assert!(matches!(
        expire(&store, &changed, now, reconcile::Check::Unconfirmed).await,
        Ok(false)
    ));
    assert!(matches!(
        expire(&store, &doc, now, reconcile::Check::Unconfirmed).await,
        Ok(true)
    ));
    assert!(matches!(
        expire(&store, &doc, now, reconcile::Check::Unconfirmed).await,
        Ok(false)
    ));
    let (status,audits):(String,i64)=sqlx::query_as("SELECT effective_status,(SELECT count(*) FROM payment_history_records WHERE kind='audit' AND parent=?1) FROM current_payment_orders WHERE id=?1")
        .bind(&id).fetch_one(&store.0).await.unwrap();
    assert_eq!((status.as_str(), audits), ("EXPIRED", 1));
}

#[test]
fn pending_reconciliation_uses_payment_method_or_provider_before_expiry() {
    let now = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
    let mut doc = json!({"status":"PENDING","expires_at":now + chrono::Duration::seconds(1),
        "order_type":"subscription","wallet_only":false,"pay_amount":3,"payment_type":"alipay_direct","provider_key":"easypay",
        "__archive_v1":{"source":"old","source_currency":"CNY"}});
    assert!(pending_reconciliation(&doc, now));
    assert!(!pending_reconciliation(
        &doc,
        now + chrono::Duration::seconds(1)
    ));
    doc["payment_type"] = "alipayx".into();
    assert!(!pending_reconciliation(&doc, now));
    doc["provider_key"] = "wxpay".into();
    assert!(pending_reconciliation(&doc, now));
    doc["status"] = "CANCELLED".into();
    assert!(!pending_reconciliation(&doc, now));
}

#[tokio::test]
async fn imported_expiry_rolls_back_reservations_on_interruption_and_retries_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("db")).await.unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let owner = uuid::Uuid::now_v7().to_string();
    let now = DateTime::<Utc>::from(SystemTime::UNIX_EPOCH);
    let doc = json!({"id":id,"user_id":owner,"order_type":"subscription","status":"PENDING",
        "payment_type":"wallet","payment_trade_no":"","wallet_only":true,"amount":5,"pay_amount":0,
        "wallet_amount":5,"wallet_recharge_amount":5,"wallet_bonus_amount":0,"plan_id":"p","expires_at":now,
        "__archive_v1":{"source":"old","wallet_hold_id":"h","inventory_status":"RESERVED"}});
    let mut tx = store.0.begin().await.unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'member@example.test','unused','user')")
        .bind(&owner).execute(&mut *tx).await.unwrap();
    store
        .store_payment_record(&mut tx, "order", &doc, 1, None)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
        INSERT INTO legacy_usage_manifest VALUES(1,'old',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_payment_order_manifest VALUES(1,'old',1,0,0,0);
        INSERT INTO legacy_stock_manifest VALUES(1,'old',1,1,1,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'old',1,0,0,0,0,0);
        INSERT INTO legacy_grant_manifest VALUES(1,'old',0,0,0,0);
        INSERT INTO legacy_wallet_history_manifest VALUES(1,'old',0,'0.00000000');
        INSERT INTO legacy_point_manifest VALUES(1,'old',0,0,'0.00000000','0.00000000');
        INSERT INTO legacy_plan_stock VALUES('p',1,1);
        CREATE TRIGGER interrupt_expiry_audit BEFORE INSERT ON payment_history_records
        WHEN NEW.kind='audit' BEGIN SELECT RAISE(ABORT,'synthetic interruption'); END;",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO legacy_order_inventory(id,plan_id,inventory_status) VALUES(?,'p','RESERVED')",
    )
    .bind(&id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO legacy_wallet_holds VALUES('h',?,'subscription_order',?,'held','5.00000000','0.00000000','5.00000000','0.00000000','0.00000000','0.00000000',1,1)")
        .bind(&owner).bind(&id).execute(&mut *tx).await.unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000',frozen_recharge_balance='5.00000000' WHERE user_id=?")
        .bind(&owner).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO legacy_hold_openings VALUES(?,'0.00000000','5.00000000','0.00000000','5.00000000',1)").bind(&owner).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO legacy_grant_openings VALUES(?,0,'0.00000000','0.00000000','0.00000000','0.00000000',1)").bind(&owner).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let run = || expire(&store, &doc, now, reconcile::Check::Unconfirmed);
    assert!(run().await.is_err());
    let snapshot = || {
        sqlx::query_as::<_,(String,i64,String,String,i64,i64,i64)>(
        "SELECT o.effective_status,p.stock_frozen,w.recharge_balance,w.frozen_recharge_balance,
            (SELECT count(*) FROM order_wallet_releases),(SELECT count(*) FROM imported_subscription_stock_releases),
            (SELECT count(*) FROM payment_history_records WHERE kind='audit')
         FROM current_payment_orders o JOIN wallet_balances w ON w.user_id=o.parent
         JOIN current_plan_stock p ON p.id='p' WHERE o.id=?").bind(&id).fetch_one(&store.0)
    };
    assert_eq!(
        snapshot().await.unwrap(),
        (
            "PENDING".into(),
            1,
            "1.00000000".into(),
            "5.00000000".into(),
            0,
            0,
            0
        )
    );
    sqlx::query("DROP TRIGGER interrupt_expiry_audit")
        .execute(&store.0)
        .await
        .unwrap();
    let (a, b) = tokio::join!(run(), run());
    assert!(matches!(
        (a, b),
        (Ok(true), Ok(false)) | (Ok(false), Ok(true))
    ));
    assert_eq!(
        snapshot().await.unwrap(),
        (
            "EXPIRED".into(),
            0,
            "6.00000000".into(),
            "0.00000000".into(),
            1,
            1,
            1
        )
    );
}
