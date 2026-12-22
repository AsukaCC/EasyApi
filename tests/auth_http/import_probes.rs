use super::*;
use std::time::Duration;

const PROXIES: &str = "admin/proxies/data";
const ACCOUNTS: &str = "admin/accounts/data";

fn proxy(name: &str, port: i64) -> Value {
    // These synthetic hosts fail before a DNS lookup; every observation is deterministic.
    json!({"name":name,"protocol":"http","host":"invalid/path","port":port})
}

async fn observations(db: &sqlx::SqlitePool, minimum: i64) -> Vec<(String, i64)> {
    tokio::time::timeout(Duration::from_secs(5),async {
        loop {
            let rows=sqlx::query_as::<_,(String,i64)>("SELECT p.name,count(*) FROM seen JOIN upstream_proxies p ON p.id=seen.id GROUP BY p.name ORDER BY p.name").fetch_all(db).await.unwrap();
            if rows.iter().map(|r| r.1).sum::<i64>()>=minimum { return rows; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("committed import observations did not arrive")
}

#[tokio::test]
async fn import_retests_each_reused_proxy_only_for_the_proxy_file() {
    let (_dir, app, db) = fixture().await;
    let auth = login(&app, "a").await;
    let jwt = auth["access_token"].as_str();
    sqlx::raw_sql("CREATE TABLE seen(id TEXT NOT NULL);
        CREATE TRIGGER seen_i AFTER INSERT ON proxy_latency BEGIN INSERT INTO seen VALUES(NEW.proxy_id); END;
        CREATE TRIGGER seen_u AFTER UPDATE ON proxy_latency BEGIN INSERT INTO seen VALUES(NEW.proxy_id); END;").execute(&db).await.unwrap();
    let a = proxy("A", 101);
    let mut bad_update = a.clone();
    bad_update["status"] = "inactive".into();
    bad_update["fallback_mode"] = "proxy".into();
    let mut renamed = a.clone();
    renamed["name"] = "z".repeat(101).into(); // Reuse keeps the stored name.
    let mut out_of_range = proxy("bad warning", 99);
    out_of_range["expiry_warn_days"] = (i64::from(i32::MAX) + 1).into();
    let file = json!({"data":{"proxies":[a,renamed,bad_update,proxy("bad",0),proxy("bad\0name",100),out_of_range],"accounts":[]}});
    let reply = api(&app, "POST", PROXIES, Some(file), jwt).await;
    assert_eq!(reply.0, 200);
    let r = &reply.1["data"];
    assert_eq!(
        (&r["proxy_created"], &r["proxy_reused"], &r["proxy_failed"]),
        (&json!(1), &json!(2), &json!(3))
    );
    assert_eq!(r["errors"].as_array().unwrap().len(), 4);
    assert_eq!(observations(&db, 3).await, vec![("A".into(), 3)]);
    let mut b = proxy("B", 102);
    b["proxy_key"] = "synthetic-alias".into();
    let account = json!({"name":"Bound","platform":"openai","type":"apikey","credentials":{"api_key":"synthetic"},"proxy_key":"synthetic-alias"});
    let file = json!({"data":{"type":"sub2api-data","version":1,"proxies":[a,b,b],"accounts":[account,{}]}});
    let (status, saved) = api(&app, "POST", ACCOUNTS, Some(file.clone()), jwt).await;
    assert_eq!(status, 200);
    let r = &saved["data"];
    assert_eq!(
        (
            r["proxy_created"].as_u64(),
            r["proxy_reused"].as_u64(),
            r["account_created"].as_u64(),
            r["account_failed"].as_u64()
        ),
        (Some(1), Some(2), Some(1), Some(1))
    );
    assert_eq!(
        observations(&db, 4).await,
        vec![("A".into(), 3), ("B".into(), 1)]
    );
    assert_eq!(api(&app, "POST", ACCOUNTS, Some(file), jwt).await.1, saved);
    let file = json!({"data":{"proxies":[b],"accounts":[]}});
    assert_eq!(api(&app, "POST", PROXIES, Some(file), jwt).await.0, 200);
    assert_eq!(
        observations(&db, 5).await,
        vec![("A".into(), 3), ("B".into(), 2)]
    );
    assert_eq!(sqlx::query_scalar::<_,String>("SELECT p.name FROM upstream_accounts a JOIN upstream_proxies p ON p.id=a.proxy_id WHERE a.name='Bound'").fetch_one(&db).await.unwrap(),"B");
}

#[tokio::test]
async fn both_imports_recheck_admin_role_before_writing_the_file() {
    use axum::body::Bytes;
    let (_dir, app, db) = fixture().await;
    for path in [PROXIES, ACCOUNTS] {
        sqlx::query("UPDATE users SET role='admin' WHERE id='a'")
            .execute(&db)
            .await
            .unwrap();
        let auth = login(&app, "a").await;
        let jwt = auth["access_token"].as_str();
        let db = db.clone();
        let body = Body::from_stream(futures_util::stream::once(async move {
            sqlx::query("UPDATE users SET role='user' WHERE id='a'")
                .execute(&db)
                .await
                .unwrap();
            let file = json!({"data":{"proxies":[proxy("late",9)],"accounts":[]}});
            Ok::<_, std::convert::Infallible>(Bytes::from(file.to_string()))
        }));
        let req = Request::post(format!("/api/v1/{path}"))
            .header("authorization", format!("Bearer {}", jwt.unwrap()))
            .header("content-type", "application/json")
            .body(body)
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            401
        );
    }
    assert_eq!(sqlx::query_as::<_,(i64,i64)>("SELECT (SELECT count(*) FROM upstream_proxies),(SELECT count(*) FROM account_import_receipts)").fetch_one(&db).await.unwrap(),(0,0));
}
