use super::*;

const OP: &str = "admin/subscriptions/assign";
const PLAN: &str = "20000000-0000-4000-8000-000000000001";

#[tokio::test]
async fn scoped_assignment_projects_active_queued_and_partial_bulk_grants() {
    for readable in [false, true] {
        let (_dir, app, db) = fixture().await;
        setup(&db).await;
        let session = login(&app, "a").await;
        let jwt = session["access_token"].as_str();
        let mut permissions = vec!["subscriptions.assign"];
        if readable {
            permissions.push("subscriptions.read");
        }
        let (status, key) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(
                json!({"name":"assign","enabled":true,"policy":{"global_permissions":permissions}}),
            ),
            jwt,
        )
        .await;
        assert_eq!(status, 200);
        let call = async |path: &str, body: Value| {
            let req = Request::post(format!("/api/v1/{path}"))
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            let status = res.status().as_u16();
            let v: Value =
                serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap()).unwrap();
            (status, v["data"].clone())
        };
        let (status, active) = call(OP, json!({"user_id":"b","group_id":PLAN})).await;
        assert_eq!(status, 200);
        assert_eq!(active["activation_status"], "active");
        let sub = &active["subscription"];
        let id = sub["id"].as_str().unwrap();
        if readable {
            assert_eq!(sub["assigned_by"], "a");
            assert!(sub.get("user").is_none() && sub.get("group").is_none());
        } else {
            assert_eq!(sub, &json!({"id":id}));
        }
        let (status, queued) = call(
            OP,
            json!({"user_id":"b","group_id":"next","notes":"private note"}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(queued["activation_status"], "pending");
        let pending = &queued["pending_subscription"];
        assert!(pending["id"].is_string());
        assert_eq!(
            pending.as_object().unwrap().len(),
            if readable { 7 } else { 1 }
        );
        if readable {
            assert_eq!(pending["group_id"], "next");
            assert!(pending["expected_activation_at"].is_string());
        }
        let (status, bulk) = call(
            "admin/subscriptions/bulk-assign",
            json!({"user_ids":["a","b","missing"],"group_id":PLAN}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(bulk["success_count"], 1);
        assert_eq!(bulk["failed_count"], 2);
        assert_eq!(bulk["statuses"]["a"], "created");
        let item = &bulk["subscriptions"][0];
        assert!(item["id"].is_string());
        assert_eq!(item.get("user_id").is_some(), readable);
        assert!(item.get("reset_cards").is_none());
        assert_eq!(
            call(&format!("admin/subscriptions/{id}/revoke"), json!({}))
                .await
                .0,
            403
        );
    }
}

#[tokio::test]
async fn expired_term_reopens_without_overwriting_original_assignment_cards_or_orphan_queue() {
    let (_dir, app, db) = fixture().await;
    setup(&db).await;
    sqlx::raw_sql("INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us,assigned_by,assigned_at_us,notes,daily_usage,weekly_usage,monthly_usage)
        VALUES('aaaaaaaa-0000-4000-8000-000000000001','b','20000000-0000-4000-8000-000000000001','expired',1,2,'b',1,'before','1','2','3');
        INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,notes,created_at_us,updated_at_us) VALUES('waiting','b','next','openai',3,'payment','fixture','PENDING','unchanged',1,1);
        INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) VALUES('card','aaaaaaaa-0000-4000-8000-000000000001','b','20000000-0000-4000-8000-000000000001','consumed',1,9,'manual','fixture','batch',0,1,1);").execute(&db).await.unwrap();
    let session = login(&app, "a").await;
    let t = session["access_token"].as_str();
    let (s,r)=api(&app,"POST",OP,Some(json!({"USER_ID":"b","Group_ID":PLAN,"notes":"after","validity_days":36500,"extra":null})),t).await;
    assert_eq!(s, 200);
    let sub = &r["data"]["subscription"];
    assert_eq!(sub["ID"], "aaaaaaaa-0000-4000-8000-000000000001");
    assert_eq!(sub["AssignedBy"], "b");
    assert_eq!(sub["AssignedAt"], "1970-01-01T00:00:00.000001Z");
    assert_eq!(sub["Notes"], "before\nafter");
    assert_eq!(sub["Status"], "active");
    assert_eq!(sub["ExpiresAt"], "2099-12-31T23:59:59Z");
    for k in ["DailyUsageUSD", "WeeklyUsageUSD", "MonthlyUsageUSD"] {
        assert_eq!(sub[k], 0);
    }
    assert_eq!(sub["WeeklyWindowStart"], sub["StartsAt"]);
    assert_eq!(sub["MonthlyWindowStart"], sub["StartsAt"]);
    let data = api(
        &app,
        "GET",
        "admin/subscriptions/aaaaaaaa-0000-4000-8000-000000000001",
        None,
        t,
    )
    .await
    .1;
    assert_eq!(data["data"]["reset_cards"]["consumed_count"], 1);
    assert_eq!(sub["ResetCards"]["consumed_count"], 0);
    let row: (String, String, String, i64) =
        sqlx::query_as("SELECT id,status,notes,updated_at_us FROM pending_subscriptions")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(
        row,
        ("waiting".into(), "PENDING".into(), "unchanged".into(), 1)
    );
}

pub(super) async fn setup(db: &sqlx::SqlitePool) {
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO groups(id,name,platform,subscription_type) VALUES('20000000-0000-4000-8000-000000000001','First plan','openai','subscription'),('next','Second plan','openai','subscription'),('cross','Other platform','anthropic','subscription');")
        .execute(db).await.unwrap();
}

#[tokio::test]
async fn grant_keeps_direct_and_pending_contracts_separate() {
    let (_dir, app, db) = fixture().await;
    setup(&db).await;
    let session = login(&app, "a").await;
    let t = session["access_token"].as_str();
    let post = |v| api(&app, "POST", OP, Some(v), t);
    let (s, r) = post(json!({"user_id":"b","group_id":PLAN,"notes":"reviewed"})).await;
    assert_eq!(s, 200, "{r}");
    let d = &r["data"];
    assert_eq!(d["activation_status"], "active");
    assert!(d.get("pending_subscription").is_none());
    let sub = &d["subscription"];
    let id = sub["ID"].as_str().unwrap();
    assert_eq!(sub["UserID"], "b");
    assert_eq!(sub["AssignedBy"], "a");
    assert_eq!(sub["Notes"], "reviewed");
    assert_eq!(sub["Group"]["ID"], PLAN);
    assert_eq!(sub["User"]["Email"], "b@example.test");
    assert_eq!(sub["AssignedByUser"]["ID"], "a");
    assert!(
        sub["User"].get("PasswordHash").is_none()
            && sub["AssignedByUser"].get("PasswordHash").is_none()
    );
    let parse = |v: &Value| chrono::DateTime::parse_from_rfc3339(v.as_str().unwrap()).unwrap();
    assert_eq!(
        parse(&sub["ExpiresAt"]) - parse(&sub["StartsAt"]),
        chrono::Duration::days(30)
    );
    assert!(sub["ResetCards"]["expiry_breakdown"].is_null());
    let (history,cards):(i64,i64)=sqlx::query_as("SELECT (SELECT COUNT(*) FROM pending_subscriptions),(SELECT COUNT(*) FROM subscription_reset_cards)").fetch_one(&db).await.unwrap();
    assert_eq!((history, cards), (0, 0));
    // A later-ending suspended term blocks too. Archived groups must not issue new grants.
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us) SELECT 'later',user_id,'next','suspended',starts_at_us,expires_at_us+123456 FROM user_subscriptions WHERE id=?").bind(id).execute(&db).await.unwrap();
    let payload = json!({"user_id":"b","group_id":PLAN,"validity_days":7,"notes":"queued"});
    let (one, two) = tokio::join!(post(payload.clone()), post(payload));
    let ((s, r), (err, e)) = if one.0 == 200 { (one, two) } else { (two, one) };
    assert_eq!((s, err), (200, 409));
    assert_eq!(e["reason"], "SUBSCRIPTION_PLATFORM_PENDING_EXISTS");
    let p = &r["data"]["pending_subscription"];
    assert_eq!(r["data"]["activation_status"], "pending");
    assert!(r["data"].get("subscription").is_none());
    assert_eq!(p["source_type"], "admin_assignment");
    assert!(p.get("source_id").is_none());
    assert_eq!(p["status"], "PENDING");
    assert_eq!(p["blocked_by_subscription_id"], "later");
    assert_eq!(p["validity_days"], 7);
    assert_eq!(p["notes"], "queued");
    assert_eq!(p["reset_card_count"], 0);
    assert_eq!(p["reset_card_validity_days"], 30);
    assert_eq!(
        parse(&p["expected_activation_at"]).timestamp_micros(),
        parse(&sub["ExpiresAt"]).timestamp_micros() + 123456
    );
    let bound:(String,String,i64)=sqlx::query_as("SELECT assigned_by,source_id,(SELECT COUNT(*) FROM pending_subscriptions) FROM pending_subscriptions WHERE id=?").bind(p["id"].as_str().unwrap()).fetch_one(&db).await.unwrap();
    assert_eq!(bound, ("a".into(), "".into(), 1));
    assert_eq!(
        post(json!({"user_id":"b","group_id":"cross","validity_days":-5}))
            .await
            .1["reason"],
        "GROUP_NOT_FOUND"
    );
}

#[tokio::test]
async fn rejects_unproven_or_invalid_grants_and_rolls_back_a_broken_receipt() {
    let (_dir, app, db) = fixture().await;
    let admin = login_only(&app, "a").await;
    let t = admin["access_token"].as_str();
    let member = login_only(&app, "b").await;
    let v = json!({"user_id":"b","group_id":PLAN});
    let post = |val| api(&app, "POST", OP, Some(val), t);
    assert_eq!(api(&app, "POST", OP, Some(v.clone()), None).await.0, 401);
    assert_eq!(
        api(
            &app,
            "POST",
            OP,
            Some(v.clone()),
            member["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    assert_eq!(post(v.clone()).await.0, 423);
    admin_compliance::acknowledge_fixture(&app, t).await;
    assert_eq!(post(v.clone()).await.0, 503);
    setup(&db).await;
    for payload in [
        json!({}),
        json!({"user_id":"b","group_id":PLAN,"validity_days":36501}),
        json!({"user_id":"b","group_id":PLAN,"validity_days":"5"}),
    ] {
        assert_eq!(post(payload).await.0, 400);
    }
    assert_eq!(
        post(json!({"user_id":"b","group_id":"missing"})).await.1["reason"],
        "GROUP_NOT_FOUND"
    );
    assert_eq!(post(json!({"user_id":"gone","group_id":PLAN})).await.0, 500);
    sqlx::query("UPDATE groups SET subscription_type='standard' WHERE id=?")
        .bind(PLAN)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(v.clone()).await.1["reason"],
        "GROUP_NOT_SUBSCRIPTION_TYPE"
    );
    sqlx::query("UPDATE groups SET subscription_type='subscription', status='inactive' WHERE id=?")
        .bind(PLAN)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        post(v.clone()).await.1["reason"],
        "SUBSCRIPTION_GROUP_INACTIVE"
    );
    sqlx::query("UPDATE groups SET status='active' WHERE id=?")
        .bind(PLAN)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TRIGGER corrupt_projection AFTER INSERT ON user_subscriptions BEGIN UPDATE user_subscriptions SET daily_usage='invalid' WHERE id=NEW.id; END;").execute(&db).await.unwrap();
    assert_eq!(post(v.clone()).await.0, 503);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM user_subscriptions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}
