use super::*;
use sqlx::Connection;

#[tokio::test]
async fn includes_self_below_tenth_and_redacts_other_identities() -> anyhow::Result<()> {
    let mut db = SqliteConnection::connect("sqlite::memory:").await?;
    sqlx::raw_sql(include_str!(
        "../../../migrations/0282_channel_monitor_config.sql"
    ))
    .execute(&mut db)
    .await?;
    sqlx::raw_sql(include_str!(
        "../../../migrations/0283_channel_monitor_history.sql"
    ))
    .execute(&mut db)
    .await?;
    sqlx::raw_sql("CREATE TABLE users(id TEXT PRIMARY KEY,email TEXT,username TEXT);
        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<12)
        INSERT INTO users SELECT printf('u%02d',i),'','viewer'||i FROM n;
        INSERT INTO monitor_watermarks VALUES(1,0,0,60000000,60000000,0,60000000);
        INSERT INTO monitor_user_metrics SELECT 60,0,'openai','g','gpt-5',id,cast(substr(id,2) AS INTEGER),
           1,100,10,0,10,100,1,250,1,60000000 FROM users;
        INSERT INTO monitor_latency_histograms VALUES(60,0,'openai','g','gpt-5','u01','ttft',100,1);
        INSERT INTO monitor_error_metrics VALUES(60,0,'openai','g','gpt-5','authentication',1,12);")
        .execute(&mut db).await?;
    let w = Window {
        start: 0,
        end: 60_000_000,
        resolution: 60,
        bucket: 60,
        platforms: vec![],
        models: vec!["gpt-5".into()],
        groups: vec![],
    };
    let public = load(&mut db, &w, "u01", false, true)
        .await
        .map_err(|_| anyhow::anyhow!("ranking query failed"))?;
    let rows = public["items"].as_array().unwrap();
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[0]["display_label"], "Other user #1");
    assert!(rows[0].get("user_id").is_none() && rows[0].get("username").is_none());
    assert_eq!(rows[0]["metrics"]["request_count"], 0);
    assert_eq!(rows[0]["metrics"]["rpm"], 0.0);
    let me = &rows[10];
    assert_eq!(me["rank"], 12);
    assert_eq!(me["display_label"], "Me");
    assert_eq!(me["metrics"]["ttft"]["p50_ms"], 100);
    assert_eq!(me["metrics"]["ttft"]["sample_count"], 0);
    let admin = load(&mut db, &w, "inactive", true, false)
        .await
        .map_err(|_| anyhow::anyhow!("admin ranking query failed"))?;
    assert_eq!(admin["items"][0]["user_id"], "u12");
    assert_eq!(admin["items"][0]["metrics"]["rpm"], 13.0);
    assert_eq!(admin["items"][0]["metrics"]["error_rate"], 0.0);
    assert_eq!(admin["items"][10]["rank"], 0);
    assert_eq!(admin["items"][10]["is_self"], true);
    Ok(())
}
