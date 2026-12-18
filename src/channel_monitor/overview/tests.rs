use super::*;
use sqlx::Connection;

#[tokio::test]
async fn shared_window_with_ignored_errors_and_public_projection() -> anyhow::Result<()> {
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
    sqlx::raw_sql(r#"CREATE TABLE groups(id TEXT,name TEXT,platform TEXT,status TEXT,deleted_at INTEGER,rate_units INTEGER);
        INSERT INTO groups VALUES('g','Group','openai','active',NULL,12500);
        UPDATE channel_monitor_config SET document=json_set(document,'$.platforms',
            json('[{"platform":"openai","enabled":true,"models":["named","idle"]}]'),'$.health_thresholds.minimum_sample',1);
        INSERT INTO monitor_watermarks VALUES(1,0,0,7200000000,7200000000,0,7200000000);
        INSERT INTO monitor_metrics VALUES
            (3600,0,'openai','g','named',2,1,1,2,30,10,0,15,25,1,100,1,1),
            (3600,3600000000,'openai','g','unknown',1,1,1,1,10,10,0,10,100,1,150,1,1);
        INSERT INTO monitor_latency_histograms VALUES
            (3600,0,'openai','g','named','00000000-0000-0000-0000-000000000000','ttft',50,1),
            (3600,3600000000,'openai','g','unknown','00000000-0000-0000-0000-000000000000','ttft',100,1);
        INSERT INTO monitor_error_metrics VALUES(3600,0,'openai','g','named','authentication',1,1);"#)
        .execute(&mut db).await?;
    let w = Window {
        start: 0,
        end: 7_200_000_000,
        resolution: 3600,
        bucket: 7200,
        groups: vec![],
        models: vec![],
        platforms: vec![],
    };
    let admin = Viewer {
        admin: true,
        hide_tp: false,
    };
    let viewer = Viewer {
        admin: false,
        hide_tp: true,
    };
    let all = load(&mut db, &w, View::Snapshot, admin)
        .await
        .map_err(|_| anyhow::anyhow!("snapshot query failed"))?;
    assert_eq!(all["metrics"]["request_count"], 5);
    assert_eq!(all["metrics"]["error_rate"], 0.2);
    assert_eq!(all["metrics"]["success_rate"], 0.6);
    assert_eq!(all["metrics"]["ttft"]["p50_ms"], 50);
    assert_eq!(all["metrics"]["ttft"]["p95_ms"], 100);
    assert_eq!(all["trend"].as_array().unwrap().len(), 1);
    assert_eq!(all["trend"][0]["metrics"], all["metrics"]);
    let public = load(&mut db, &w, View::Snapshot, viewer)
        .await
        .map_err(|_| anyhow::anyhow!("viewer query failed"))?;
    assert_eq!(public["health"], all["health"]);
    assert_eq!(public["metrics"]["token_count"], 0);
    assert!(public["metrics"].get("upstream_attempt_count").is_none());
    assert!(public["config"]["group_ids"].is_null());
    assert!(public["config"]["platforms"][0]["models"].is_null());
    let models = load(&mut db, &w, View::Models, admin)
        .await
        .map_err(|_| anyhow::anyhow!("model query failed"))?;
    let names: Vec<_> = models["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["model"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["named", "__other__", "idle"]);
    let matrix = load(&mut db, &w, View::Matrix(GroupBy::PlatformGroup), viewer)
        .await
        .map_err(|_| anyhow::anyhow!("matrix query failed"))?;
    let group = &matrix["items"][0];
    assert_eq!(group["group_name"], "Group");
    assert_eq!(group["rate_multiplier"], 1.25);
    assert_eq!(group["buckets"][0]["metrics"], public["metrics"]);
    assert_eq!(group["health"], public["health"]);
    Ok(())
}
