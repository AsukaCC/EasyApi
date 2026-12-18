use super::*;

const PATH: &str = "subscriptions/pending/p/activate-now";
async fn seed(db: &sqlx::SqlitePool) {
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
      INSERT INTO groups(id,name,platform,subscription_type) VALUES ('g','New','openai','subscription'),('old','Old','OPENAI','subscription'),('other','Other','gemini','subscription');
      INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,daily_usage,notes) VALUES ('s','b','g','active',1,4102444800000000,'2.1','previous'),('paused','b','old','suspended',1,4102444800000000,'3',''),('different','b','other','active',1,4102444800000000,'4',''),('foreign','a','old','active',1,4102444800000000,'5','');
      INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,assigned_by,notes,reset_card_count,reset_card_validity_days,created_at_us,updated_at_us) VALUES('p','b','g','openai',9,'payment','order','PENDING','a','from plan',3,12,1,1);
      INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) VALUES('old-card','s','b','g','consumed',1,9,'payment','order','original',1,1,1);").execute(db).await.unwrap();
}
async fn activate(app: &Router, t: Option<&str>) -> (u16, Value) {
    api(
        app,
        "POST",
        PATH,
        Some(json!({"confirm_forfeit_current":true})),
        t,
    )
    .await
}

#[tokio::test]
async fn legacy_activation_needs_verified_cards_and_pending_but_not_consume_replays() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let token = login(&app, "b").await;
    let t = token["access_token"].as_str();
    sqlx::raw_sql(
        r#"UPDATE installation SET native_dispatch=0;
        INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0');
        INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
        INSERT INTO legacy_payment_order_manifest VALUES(1,'src',0,0,0,0);
        INSERT INTO legacy_payment_config VALUES(1,'src','{"subscription_enabled":"off"}','',0,0);
        INSERT INTO legacy_payment_access_policy VALUES(1,'src',0);
        INSERT INTO legacy_pending_manifest VALUES(1,'src',1,1,0,0,3);
        INSERT INTO legacy_reset_card_manifest VALUES(1,'foreign',1,0,1,0,0,1);"#,
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(activate(&app, t).await.0, 404);
    for (change, expected) in [
        ("UPDATE legacy_payment_config SET settings='{}'", 503),
        ("UPDATE legacy_payment_access_policy SET admin_only=1", 403),
        (
            "UPDATE legacy_payment_access_policy SET admin_only=0; UPDATE legacy_reset_card_manifest SET source_id='src'; UPDATE legacy_pending_manifest SET source_id='foreign'",
            503,
        ),
        (
            "UPDATE legacy_pending_manifest SET source_id='src'; UPDATE panel_settings SET backend_mode_enabled=1",
            403,
        ),
    ] {
        sqlx::raw_sql(change).execute(&db).await.unwrap();
        assert_eq!(activate(&app, t).await.0, expected);
    }
    sqlx::query("UPDATE panel_settings SET backend_mode_enabled=0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(activate(&app, t).await.0, 200);
}

#[tokio::test]
async fn bounded_grant_with_archive_and_expired_blockers_creates_distinct_term() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let token = login(&app, "b").await;
    let t = token["access_token"].as_str();
    let r = api(
        &app,
        "POST",
        "subscriptions/pending/missing/activate-now",
        Some(json!({"confirm_forfeit_current":true})),
        t,
    )
    .await;
    assert_eq!(
        (r.0, r.1["reason"].as_str()),
        (404, Some("PENDING_SUBSCRIPTION_NOT_FOUND"))
    );
    sqlx::raw_sql("UPDATE pending_subscriptions SET status='CANCELLED'; UPDATE user_subscriptions SET deleted_at=1 WHERE id='s'; UPDATE user_subscriptions SET expires_at_us=1 WHERE id='paused'").execute(&db).await.unwrap();
    assert_eq!(activate(&app, t).await.0, 409);
    sqlx::query("UPDATE pending_subscriptions SET status='PENDING',source_type=?,source_id=?,validity_days=9223372036854775807 WHERE id='p'").bind("项".repeat(14)).bind("界".repeat(43)).execute(&db).await.unwrap();
    for (n, days) in [(1001, 30), (1, 3651), (1, 0)] {
        sqlx::query(
            "UPDATE pending_subscriptions SET reset_card_count=?,reset_card_validity_days=?",
        )
        .bind(n)
        .bind(days)
        .execute(&db)
        .await
        .unwrap();
        let r = activate(&app, t).await;
        if days > 0 {
            assert_eq!(
                (r.0, r.1["reason"].as_str()),
                (400, Some("RESET_CARD_INVALID_INPUT"))
            );
            continue;
        }
        assert_eq!(r.0, 200);
        let sub = &r.1["data"]["subscription"];
        assert_ne!(sub["id"], "s");
        assert_eq!(sub["AssignedBy"], "a");
        assert_eq!(sub["Notes"], "from plan");
        assert_eq!(sub["expires_at"], "2099-12-31T23:59:59Z");
        assert!(sub["weekly_window_start"].is_null());
        assert!(
            r.1["data"]["pending_subscription"]
                .get("forfeited_subscription_ids")
                .is_none()
        );
        let card:(String,String,i64)=sqlx::query_as("SELECT source_type,source_id,expires_us-issued_us FROM subscription_reset_cards WHERE subscription_id=?").bind(sub["id"].as_str().unwrap()).fetch_one(&db).await.unwrap();
        assert_eq!(
            card,
            (
                "b3fdde92-ad8b-5330-bf3f-5c18974c5d1c".into(),
                "bba9f195-5daf-54e0-ae6e-935faf4dca84".into(),
                30 * 86_400_000_000
            )
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_subscriptions")
            .fetch_one(&db)
            .await
            .unwrap(),
        5
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscription_reset_cards")
            .fetch_one(&db)
            .await
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn explicit_confirmation_once_forfeits_only_owners_current_platform_and_fills_missing_cards()
{
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let b = login(&app, "b").await;
    let t = b["access_token"].as_str();
    let a = login(&app, "a").await;
    assert_eq!(activate(&app, None).await.0, 401);
    assert_eq!(activate(&app, a["access_token"].as_str()).await.0, 403);
    for v in [
        json!({}),
        json!({"confirm_forfeit_current":false}),
        json!({"confirm_forfeit_current":null}),
    ] {
        let r = api(&app, "POST", PATH, Some(v), t).await;
        assert_eq!(
            (r.0, r.1["reason"].as_str()),
            (400, Some("CONFIRMATION_REQUIRED"))
        );
    }
    assert_eq!(
        api(
            &app,
            "POST",
            PATH,
            Some(json!({"confirm_forfeit_current":"yes"})),
            t
        )
        .await
        .0,
        400
    );
    let (a, b) = tokio::join!(activate(&app, t), activate(&app, t));
    let (ok, fail) = if a.0 == 200 { (a, b) } else { (b, a) };
    assert_eq!(ok.0, 200);
    assert_eq!(
        (fail.0, fail.1["reason"].as_str()),
        (409, Some("PENDING_SUBSCRIPTION_NOT_PENDING"))
    );
    let r = &ok.1["data"];
    assert_eq!(r["activation_status"], "active");
    assert_eq!(
        r["pending_subscription"]["forfeited_subscription_ids"],
        json!(["paused", "s"])
    );
    assert_eq!(r["pending_subscription"]["activation_mode"], "immediate");
    let sub = &r["subscription"];
    assert_eq!(sub["id"], "s");
    assert_eq!(sub["ID"], "s");
    assert_eq!(sub["daily_usage_points"], 0);
    assert_eq!(sub["reset_cards"]["available_count"], 2);
    assert!(sub.get("AssignedByUser").is_none());
    let unchanged:i64=sqlx::query_scalar("SELECT count(*) FROM user_subscriptions WHERE id IN ('foreign','different') AND expires_at_us=4102444800000000 AND status='active'").fetch_one(&db).await.unwrap();
    assert_eq!(unchanged, 2);
    let (start,end,notes,anchor):(i64,i64,String,i64)=sqlx::query_as("SELECT starts_at_us,expires_at_us,notes,weekly_window_start_us FROM user_subscriptions WHERE id='s'").fetch_one(&db).await.unwrap();
    assert_eq!(end - start, 9 * 86_400_000_000);
    assert_eq!(start, anchor);
    assert_eq!(notes, "previous\nfrom plan");
    let cards:Vec<(i64,String,String,i64)>=sqlx::query_as("SELECT grant_index,status,grant_batch_id,expires_us-issued_us FROM subscription_reset_cards ORDER BY grant_index").fetch_all(&db).await.unwrap();
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[1], (1, "consumed".into(), "original".into(), 8));
    assert_eq!(cards[0].2, cards[2].2);
    assert_eq!(cards[2].3, 12 * 86_400_000_000);
    assert_eq!(
        api(&app, "GET", "subscriptions/pending", None, t).await.1["data"],
        json!([])
    );
}

#[tokio::test]
async fn max_grant_uses_fallback_source_and_counts_a_revoked_card_as_already_issued() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let token = login(&app, "b").await;
    let t = token["access_token"].as_str();
    sqlx::raw_sql("UPDATE pending_subscriptions SET source_type='  ',source_id='  ',reset_card_count=1000,reset_card_validity_days=3650;
        UPDATE subscription_reset_cards SET user_id='a',source_type='pending_subscription',source_id='p',status='revoked',grant_index=999 WHERE id='old-card';").execute(&db).await.unwrap();
    assert_eq!(activate(&app, t).await.0, 503);
    let state:(String,String,i64)=sqlx::query_as("SELECT p.status,s.status,(SELECT count(*) FROM subscription_reset_cards) FROM pending_subscriptions p JOIN user_subscriptions s ON s.id='paused' WHERE p.id='p'").fetch_one(&db).await.unwrap();
    assert_eq!(state, ("PENDING".into(), "suspended".into(), 1));
    sqlx::query("UPDATE subscription_reset_cards SET user_id='b' WHERE id='old-card'")
        .execute(&db)
        .await
        .unwrap();
    let r = activate(&app, t).await;
    assert_eq!(r.0, 200);
    assert_eq!(
        r.1["data"]["subscription"]["reset_cards"]["available_count"],
        999
    );
    let counts:(i64,i64,i64,i64,i64)=sqlx::query_as("SELECT count(*),count(DISTINCT grant_batch_id),min(grant_index),max(grant_index),min(expires_us-issued_us) FROM subscription_reset_cards WHERE source_type='pending_subscription' AND source_id='p' AND status='available'").fetch_one(&db).await.unwrap();
    assert_eq!(counts, (999, 1, 0, 998, 3650 * 86_400_000_000));
    assert_eq!(activate(&app, t).await.0, 409);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscription_reset_cards")
            .fetch_one(&db)
            .await
            .unwrap(),
        1000
    );
}

#[tokio::test]
async fn unavailable_target_keeps_pending_and_a_late_failure_rolls_back_every_grant() {
    let (_dir, app, db) = fixture().await;
    seed(&db).await;
    let b = login(&app, "b").await;
    let t = b["access_token"].as_str();
    sqlx::query("UPDATE groups SET status='disabled' WHERE id='g'")
        .execute(&db)
        .await
        .unwrap();
    let res = activate(&app, t).await;
    assert_eq!(
        (res.0, res.1["reason"].as_str()),
        (409, Some("SUBSCRIPTION_ACTIVATION_TARGET_UNAVAILABLE"))
    );
    let (s,delta,err):(String,i64,String)=sqlx::query_as("SELECT status,expected_activation_us-updated_at_us,last_error FROM pending_subscriptions WHERE id='p'").fetch_one(&db).await.unwrap();
    assert_eq!(
        (s.as_str(), delta, err.as_str()),
        (
            "PENDING",
            300_000_000,
            "target subscription group is unavailable"
        )
    );
    sqlx::raw_sql("UPDATE groups SET status='active'; CREATE TRIGGER late BEFORE UPDATE OF activation_mode ON pending_subscriptions WHEN new.status='ACTIVATED' BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    assert_eq!(activate(&app, t).await.0, 503);
    let state:(String,String,i64,i64)=sqlx::query_as("SELECT status,daily_usage,(SELECT count(*) FROM subscription_reset_cards),(SELECT count(*) FROM user_subscriptions WHERE expires_at_us=4102444800000000) FROM user_subscriptions WHERE id='s'").fetch_one(&db).await.unwrap();
    assert_eq!(state, ("active".into(), "2.1".into(), 1, 4));
    sqlx::query("DROP TRIGGER late").execute(&db).await.unwrap();
    assert_eq!(activate(&app, t).await.0, 200);
}
