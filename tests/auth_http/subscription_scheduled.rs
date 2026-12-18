use super::*;

async fn run(store: &easyapi::Store) {
    easyapi::expire_and_activate(store, chrono_tz::UTC)
        .await
        .unwrap();
}

#[tokio::test]
async fn scan_orders_due_before_null_limits_each_batch_and_skips_future() {
    let (dir, _, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<101) INSERT INTO groups(id,name,platform,subscription_type) SELECT 'q'||i,'Queue '||i,'q'||i,'subscription' FROM n; INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,expected_activation_us,created_at_us,updated_at_us) SELECT id,'a',id,platform,2,'manual','PENDING',CASE WHEN id='q101' THEN 4000000000000001 ELSE 1 END,1,1 FROM groups WHERE id LIKE 'q%';").execute(&db).await.unwrap();
    run(&store).await;
    let pending = || {
        sqlx::query_scalar::<_, String>(
            "SELECT id FROM pending_subscriptions WHERE status='PENDING' ORDER BY id",
        )
        .fetch_all(&db)
    };
    assert_eq!(pending().await.unwrap(), ["p", "q101"]);
    run(&store).await;
    assert_eq!(pending().await.unwrap(), ["q101"]);
}

#[tokio::test]
async fn incomplete_candidate_only_runs_proven_local_default_job() {
    let (dir, _, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql("UPDATE installation SET native_dispatch=0; INSERT INTO user_creation_audit(user_id,actor_id,role,created_at) VALUES('a','b','user','t'); INSERT INTO default_subscription_jobs(user_id,ordinal,group_id,validity_days,outcome) VALUES('a',0,'G',7,'pending'); INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,created_at_us,updated_at_us) VALUES('local','a','g','openai',7,'default_subscription','a:G','PENDING',1,1);").execute(&db).await.unwrap();
    run(&store).await;
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM pending_subscriptions ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(statuses, ["ACTIVATED", "PENDING"]);
}

async fn seed(db: &sqlx::SqlitePool) {
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES ('g','Queue','openai','subscription'),('old','Old','OPENAI','subscription'),('older','Older','openai','subscription');
        INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,assigned_by,notes,reset_card_count,reset_card_validity_days,created_at_us,updated_at_us) VALUES('p','b','g','openai',5,'payment','order','PENDING','a','plan',3,12,1,1);").execute(db).await.unwrap();
}

#[tokio::test]
async fn scheduled_reschedules_to_latest_live_blocker_then_activates_only_once() {
    let (dir, _, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,weekly_usage) VALUES ('a1','b','older','active',1,4000000000000000,'21'),('s','b','old','suspended',1,4000000000000001,'22'),('foreign','a','g','active',1,4000000000000002,'23'),('archived','b','g','active',1,2,'24'); UPDATE user_subscriptions SET deleted_at=1 WHERE id='archived';").execute(&db).await.unwrap();
    run(&store).await;
    let w: (String, Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT status,blocked_by,expected_activation_us FROM pending_subscriptions",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        w,
        ("PENDING".into(), Some("s".into()), Some(4000000000000001))
    );
    sqlx::raw_sql("UPDATE user_subscriptions SET expires_at_us=2 WHERE id IN ('s','a1'); UPDATE pending_subscriptions SET expected_activation_us=2").execute(&db).await.unwrap();
    tokio::join!(run(&store), run(&store));
    let (mode,ids,term,actor,note,days,cards):(String,String,String,String,String,i64,i64)=sqlx::query_as("SELECT p.activation_mode,p.forfeited_subscription_ids,s.id,s.assigned_by,s.notes,s.expires_at_us-s.starts_at_us,(SELECT count(*) FROM subscription_reset_cards WHERE subscription_id=s.id AND issued_us=p.activated_at_us AND expires_us-issued_us=12*86400000000) FROM pending_subscriptions p JOIN user_subscriptions s ON s.id=p.activated_subscription_id").fetch_one(&db).await.unwrap();
    assert_eq!(
        (
            mode.as_str(),
            ids.as_str(),
            actor.as_str(),
            note.as_str(),
            days,
            cards
        ),
        ("scheduled", "[]", "a", "plan", 5 * 86400000000, 3)
    );
    assert_ne!(term, "archived");
    let states:Vec<(String,String,String)>=sqlx::query_as("SELECT id,status,weekly_usage FROM user_subscriptions WHERE id IN ('a1','s','archived','foreign') ORDER BY id").fetch_all(&db).await.unwrap();
    assert_eq!(
        states
            .iter()
            .map(|(i, s, w)| (i.as_str(), s.as_str(), w.as_str()))
            .collect::<Vec<_>>(),
        [
            ("a1", "expired", "21"),
            ("archived", "active", "24"),
            ("foreign", "active", "23"),
            ("s", "suspended", "22")
        ]
    );
}

#[tokio::test]
async fn no_migration_evidence_no_write_and_read_switch_is_not_a_scheduler_switch() {
    let (dir, _, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql(r#"UPDATE installation SET native_dispatch=0; INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('old','a','old',1,2);
    INSERT INTO legacy_usage_manifest VALUES(1,'src',0,NULL,NULL,'0','0','0'); INSERT INTO legacy_grant_manifest VALUES(1,'src',0,0,0,0); INSERT INTO legacy_hold_manifest VALUES(1,'src',0,0,0,0,0,0);
    INSERT INTO legacy_payment_order_manifest VALUES(1,'src',0,0,0,0); INSERT INTO legacy_payment_config VALUES(1,'src','{"subscription_enabled":"off"}','',0,0); INSERT INTO legacy_pending_manifest VALUES(1,'src',1,1,0,0,3); INSERT INTO legacy_reset_card_manifest VALUES(1,'foreign',0,0,0,0,0,0);"#).execute(&db).await.unwrap();
    run(&store).await;
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM user_subscriptions WHERE id='old'")
            .fetch_one(&db)
            .await
            .unwrap(),
        "active"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT updated_at_us FROM pending_subscriptions")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    sqlx::query("UPDATE legacy_reset_card_manifest SET source_id='src'")
        .execute(&db)
        .await
        .unwrap();
    run(&store).await;
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT activation_mode FROM pending_subscriptions")
            .fetch_one(&db)
            .await
            .unwrap(),
        "scheduled"
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM user_subscriptions WHERE id='old'")
            .fetch_one(&db)
            .await
            .unwrap(),
        "expired"
    );
}

#[tokio::test]
async fn late_failure_rolls_back_and_does_not_starve_another_owner() {
    let (dir, _, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,created_at_us,updated_at_us) VALUES('z','a','g','openai',3,'manual','PENDING',1,1); CREATE TRIGGER broken BEFORE UPDATE OF activation_mode ON pending_subscriptions WHEN new.id='p' BEGIN SELECT RAISE(ABORT,'fixture secret error'); END").execute(&db).await.unwrap();
    run(&store).await;
    let v:(String,String,Option<i64>,i64)=sqlx::query_as("SELECT status,last_error,expected_activation_us-updated_at_us,(SELECT count(*) FROM user_subscriptions WHERE user_id='b') FROM pending_subscriptions WHERE id='p'").fetch_one(&db).await.unwrap();
    assert_eq!(
        v,
        (
            "PENDING".into(),
            "activation deferred".into(),
            Some(60000000),
            0
        )
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscription_reset_cards")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM pending_subscriptions WHERE id='z'")
            .fetch_one(&db)
            .await
            .unwrap(),
        "ACTIVATED"
    );
    sqlx::raw_sql("DROP TRIGGER broken; UPDATE groups SET status='disabled' WHERE id='g'; UPDATE pending_subscriptions SET expected_activation_us=NULL WHERE id='p'").execute(&db).await.unwrap();
    run(&store).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT expected_activation_us-updated_at_us FROM pending_subscriptions WHERE id='p'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        300000000
    );
}

#[tokio::test]
async fn racing_expiry_scan_and_owner_confirmation_have_one_entitlement() {
    let (dir, app, db) = fixture().await;
    seed(&db).await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    let t = login(&app, "b").await;
    let t = t["access_token"].as_str();
    let (_, res) = tokio::join!(
        run(&store),
        api(
            &app,
            "POST",
            "subscriptions/pending/p/activate-now",
            Some(json!({"confirm_forfeit_current":true})),
            t
        )
    );
    let (mode,n,c):(String,i64,i64)=sqlx::query_as("SELECT activation_mode,(SELECT count(*) FROM user_subscriptions),(SELECT count(*) FROM subscription_reset_cards) FROM pending_subscriptions WHERE status='ACTIVATED'").fetch_one(&db).await.unwrap();
    assert_eq!((n, c), (1, 3));
    assert!(matches!(
        (mode.as_str(), res.0),
        ("scheduled", 409) | ("immediate", 200)
    ));
}
