use super::*;
use crate::accounts::{crypto, dto::PrivateFields};
use serde_json::json;

#[tokio::test]
async fn due_plan_rechecks_edits_and_records_only_one_result_per_slot() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
    // Exercise the real scheduled probe and SSE reader without an external account.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::sync::Arc::get_mut(&mut store.8).unwrap().url_allowlist = serde_yaml_ng::from_str(
        "upstream_hosts: ['127.0.0.1']\nallow_private_hosts: true\nallow_insecure_http: true",
    )
    .unwrap();
    let app = axum::Router::new().route(
        "/v1/responses",
        axum::routing::post(|| async {
            (
                [("content-type", "text/event-stream")],
                concat!(
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Synthetic\"}\n\n",
                    "data: {\"type\":\"response.completed\"}\n\n"
                ),
            )
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let id = uuid::Uuid::now_v7().to_string();
    let fields: PrivateFields = serde_json::from_value(json!({
        "credentials":{"base_url":base,"api_key":uuid::Uuid::now_v7().to_string()}
    }))
    .unwrap();
    let sealed = crypto::seal(&store.1, &id, &fields).ok().unwrap();
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'fixture','openai','apikey')")
        .bind(&id).execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status)
        VALUES(?,?,randomblob(32),'fixture',0,1,1,10000,1,'error')").bind(&id).bind(sealed).execute(&store.0).await.unwrap();
    let due = "2001-01-01T00:00:00Z";
    sqlx::query("INSERT INTO scheduled_test_plans(id,account_id,max_results,next_run_at) VALUES('plan',?,1,?)")
        .bind(&id).bind(due).execute(&store.0).await.unwrap();
    let attempt = async || claim(&store, "plan", due).await.ok().unwrap();
    let (old, _) = attempt().await.unwrap();
    assert!(attempt().await.is_none());
    sqlx::query("UPDATE scheduled_test_plans SET enabled=0")
        .execute(&store.0)
        .await
        .unwrap();
    assert!(attempt().await.is_none());
    let mut db = store.0.acquire().await.unwrap();
    assert!(matches!(
        old.authorize(&mut db, &id).await,
        Err(Error::Denied)
    ));
    drop(db);
    sqlx::query("UPDATE scheduled_test_plans SET enabled=1")
        .execute(&store.0)
        .await
        .unwrap();
    let (stale, _) = attempt().await.unwrap();
    sqlx::query("UPDATE scheduled_test_claims SET expires_at=0")
        .execute(&store.0)
        .await
        .unwrap();
    let (first, second) = tokio::join!(scan(&store, chrono_tz::UTC), scan(&store, chrono_tz::UTC));
    first.ok().unwrap();
    second.ok().unwrap();
    let status = async || {
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM upstream_account_data WHERE account_id=?",
        )
        .bind(&id)
        .fetch_one(&store.0)
        .await
        .unwrap()
    };
    assert_eq!(status().await, "error");
    let mut db = store.0.acquire().await.unwrap();
    assert!(matches!(
        stale.authorize(&mut db, &id).await,
        Err(Error::Denied)
    ));
    drop(db);
    let records = async || {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT status,response_text,error_message FROM scheduled_test_results",
        )
        .fetch_all(&store.0)
        .await
        .unwrap()
    };
    let rows = records().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "success");
    assert!(rows[0].1.contains("Synthetic"));
    sqlx::query("UPDATE scheduled_test_plans SET next_run_at=?,auto_recover=1")
        .bind(due)
        .execute(&store.0)
        .await
        .unwrap();
    scan(&store, chrono_tz::UTC).await.ok().unwrap();
    assert_eq!(status().await, "active");
    sqlx::query("UPDATE scheduled_test_plans SET next_run_at=?,model_id='gpt-5.4'")
        .bind(due)
        .execute(&store.0)
        .await
        .unwrap();
    scan(&store, chrono_tz::UTC).await.ok().unwrap();
    let rows = records().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "failed");
    assert!(!rows[0].2.is_empty());
    server.abort();
}
