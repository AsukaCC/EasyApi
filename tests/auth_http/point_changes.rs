use super::*;

const PATH: &str = "admin/users/point-changes";

#[tokio::test]
async fn short_decimal_events_exclude_zero_buckets_before_pagination() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
         INSERT INTO users(id,email,role,password_hash) VALUES('owner','owner@example.test','user','fixture');
         INSERT INTO admin_wallet_events VALUES
         ('one','owner','actor','credit','12','12','0','0','12','0','0','ref','',1),
         ('two','owner','actor','debit','-0.25','-0.25','0.0','12','11.75','0','0','ref','',2),
         ('three','owner','actor','credit','0.00000001','-0.00','0.00000001','11.75','11.75','0','0.00000001','ref','',3);",
    )
    .execute(&db)
    .await
    .unwrap();
    let (status, page) = api(
        &app,
        "GET",
        &format!("{PATH}?page_size=1&page=2"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["data"]["total"], 3);
    let row = &page["data"]["items"][0];
    assert_eq!(row["id"], "two:recharge");
    assert_eq!(row["amount"].to_string(), "-0.25000000");
    assert_eq!(row["balance_before"].to_string(), "12.00000000");
    assert_eq!(row["balance_after"].to_string(), "11.75000000");
    let (status, page) = api(
        &app,
        "GET",
        &format!("{PATH}?point_type=bonus&direction=increase"),
        None,
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["data"]["total"], 1);
    assert_eq!(
        page["data"]["items"][0]["balance_after"].to_string(),
        "11.75000001"
    );
    sqlx::query("UPDATE admin_wallet_events SET recharge_amount='0.000000001' WHERE id='two'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", PATH, None, jwt).await.0, 503);
}

#[tokio::test]
async fn point_changes_requires_admin_then_valid_filters_and_reconciled_source() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let ordinary = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let invalid = format!("{PATH}?direction=no");
    assert_eq!(api(&app, "GET", &invalid, None, None).await.0, 401);
    assert_eq!(
        api(
            &app,
            "GET",
            &invalid,
            None,
            ordinary["access_token"].as_str()
        )
        .await
        .0,
        403
    );
    for (q, message) in [
        ("direction=no", "Invalid direction"),
        ("point_type=other&user_id=no", "Invalid point_type"),
        ("user_id=no", "Invalid user ID"),
        ("start_time=2020-03-01", "Invalid start_time"),
        ("end_time=2020-03-01T00:00:00", "Invalid end_time"),
        (
            "start_time=2020-01-01T00:00:01Z&end_time=2020-01-01T00:00:01Z",
            "end_time must be after start_time",
        ),
    ] {
        let (s, v) = api(&app, "GET", &format!("{PATH}?{q}"), None, jwt).await;
        assert_eq!((s, v["message"].as_str()), (400, Some(message)));
    }
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0); INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'legacy',0,'0','0','0'); INSERT INTO legacy_wallet_history_manifest VALUES(1,'legacy',0,'0.00000000');").execute(&db).await.unwrap();
    assert_eq!(api(&app, "GET", PATH, None, jwt).await.0, 503);
    sqlx::query(
        "INSERT INTO legacy_point_manifest VALUES(1,'other',0,0,'0.00000000','0.00000000')",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(api(&app, "GET", PATH, None, jwt).await.0, 503);
    sqlx::query("UPDATE legacy_point_manifest SET source_id='legacy'")
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = api(&app, "GET", &format!("{PATH}?page_size=500"), None, jwt).await;
    assert_eq!(s, 200);
    assert_eq!(
        v["data"],
        json!({"items":[],"total":0,"page":1,"page_size":100})
    );
}

#[tokio::test]
async fn point_changes_filters_split_rows_and_checks_bucket_snapshots_exactly() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let old = uuid::Uuid::now_v7().to_string();
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO users(id,email,username,role,password_hash,deleted_at) VALUES(?,'same@example.test','Ä_%\\old','user','x','then'),(?,'same@example.test','live','user','x',NULL)").bind(&old).bind(&id).execute(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0); INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'s',0,'0','0','0'); INSERT INTO legacy_wallet_history_manifest VALUES(1,'s',4,'0.00000000'); INSERT INTO legacy_point_manifest VALUES(1,'s',4,6,'-0.00000001','-0.50000000');").execute(&db).await.unwrap();
    for (tx, owner, action, us, version, vals) in [
        (
            "x",
            &id,
            "capture",
            2,
            1,
            [
                "0.00000000",
                "-0.50000000",
                "1.00000000",
                "1.00000000",
                "2.00000000",
                "2.00000000",
            ],
        ),
        (
            "y",
            &old,
            "hold",
            2,
            1,
            [
                "-0.00000001",
                "-0.10000000",
                "999999999999.99999999",
                "999999999999.99999998",
                "999999999999.99999999",
                "999999999999.99999999",
            ],
        ),
        (
            "z",
            &id,
            "release",
            1,
            0,
            [
                "0.00000001",
                "0.10000000",
                "0.00000000",
                "0.00000001",
                "0.00000000",
                "0.10000000",
            ],
        ),
        (
            "w",
            &id,
            "debit",
            1,
            1,
            [
                "-0.00000001",
                "0.00000000",
                "0.00000001",
                "0.00000000",
                "0.00000000",
                "0.00000000",
            ],
        ),
    ] {
        sqlx::query(
            "INSERT INTO legacy_wallet_history VALUES(?,?,?,'0.00000000','ref','unsearchable',?)",
        )
        .bind(tx)
        .bind(owner)
        .bind(action)
        .bind(us)
        .execute(&db)
        .await
        .unwrap();
        let mut q = sqlx::query("INSERT INTO legacy_point_details VALUES(?,?,?,?,?,?,?,?,?)")
            .bind(tx)
            .bind(if tx == "y" {
                "subscription_order"
            } else {
                "fixture"
            })
            .bind(version);
        for v in vals {
            q = q.bind(v);
        }
        q.execute(&db).await.unwrap();
    }
    for (query, total) in [
        ("", 6),
        ("point_type=bonus", 3),
        ("source_type=subscription_order", 2),
        (
            "source_type=subscription_order&point_type=bonus&direction=decrease",
            1,
        ),
        ("source_type=subscription_order&direction=increase", 0),
        ("source_type=fixture&page_size=1&page=2", 4),
        ("source_type=unknown", 0),
        ("direction=increase", 2),
        ("direction=decrease", 3),
        ("keyword=%20SaMe%20", 6),
        ("keyword=%C3%A4%5F%25%5C", 2),
        ("keyword=unsearchable", 0),
        ("keyword=ref", 0),
        ("start_time=1970-01-01T08:00:00.0000018%2B08:00", 3),
        ("end_time=1970-01-01T00:00:00.0000012Z", 0),
    ] {
        let (s, v) = api(&app, "GET", &format!("{PATH}?{query}"), None, jwt).await;
        assert_eq!(s, 200);
        assert_eq!(v["data"]["total"], total, "{query}");
    }
    let (_, v) = api(&app, "GET", PATH, None, jwt).await;
    let items = v["data"]["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "y:bonus",
            "y:recharge",
            "x:bonus",
            "z:bonus",
            "z:recharge",
            "w:recharge"
        ]
    );
    assert!(items[0]["balance_before"].is_null() && items[0]["balance_after"].is_null());
    assert_eq!(
        items[1]["balance_before"].to_string(),
        "1999999999999.99999998"
    );
    assert_eq!(
        items[1]["balance_after"].to_string(),
        "1999999999999.99999997"
    );
    assert_eq!(items[1]["frozen_amount"].to_string(), "0.00000001");
    assert_eq!(items[2]["amount"].as_f64(), Some(0.0));
    assert_eq!(items[2]["frozen_amount"].to_string(), "-0.50000000");
    assert_eq!(items[2]["balance_after"].to_string(), "3.00000000");
    assert!(items[3]["balance_before"].is_null());
    assert_eq!(items[3]["frozen_amount"].to_string(), "-0.10000000");
    let (_, page) = api(
        &app,
        "GET",
        &format!("{PATH}?user_id={old}&page=2&limit=1"),
        None,
        jwt,
    )
    .await;
    assert_eq!(page["data"]["items"], json!([items[1]]));
    assert_eq!(page["data"]["total"], 2);
    let (_, empty) = api(
        &app,
        "GET",
        &format!("{PATH}?user_id={}", uuid::Uuid::now_v7()),
        None,
        jwt,
    )
    .await;
    assert_eq!(empty["data"]["total"], 0);
}
