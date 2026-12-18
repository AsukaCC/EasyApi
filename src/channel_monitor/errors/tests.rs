use super::*;
use sqlx::Connection;

#[tokio::test]
async fn viewer_uses_only_rollups_and_admin_uses_latest_distinct_samples() -> anyhow::Result<()> {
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
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let bucket = now / 60_000_000 * 60_000_000 - 60_000_000;
    sqlx::query("INSERT INTO monitor_watermarks VALUES(1,?1,?1,?2,?2,?1,?2)")
        .bind(bucket)
        .bind(now)
        .execute(&mut db)
        .await?;
    sqlx::query("INSERT INTO monitor_error_metrics VALUES(60,?1,'openai','g','gpt-5','upstream_5xx',1,8),
        (60,?1,'openai','g','gpt-5','authentication',1,2),(60,?1,'openai','g','gpt-5','timeout',2,15)")
        .bind(bucket).execute(&mut db).await?;
    let result = load(&mut db, "model=gpt-5", false)
        .await
        .map_err(|_| anyhow::anyhow!("viewer read failed"))?;
    let items = result["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0],
        json!({"category":"upstream_5xx","ignored":false,"count":0,"rate":0.8})
    );
    assert_eq!(
        items[1],
        json!({"category":"authentication","ignored":true,"count":0,"rate":0.2})
    );
    sqlx::raw_sql("CREATE TABLE installation(singleton INTEGER,native_dispatch INTEGER);
        INSERT INTO installation VALUES(1,0);
        CREATE TABLE user_error_events(created_us INTEGER,id TEXT,kind TEXT,is_count_tokens INTEGER,status_code INTEGER);")
        .execute(&mut db).await?;
    sqlx::raw_sql(include_str!(
        "../../../migrations/0284_monitor_error_inputs.sql"
    ))
    .execute(&mut db)
    .await?;
    sqlx::raw_sql(include_str!(
        "../../../migrations/0285_monitor_error_samples.sql"
    ))
    .execute(&mut db)
    .await?;
    // Same tag across two requests is one grouped detail; a newer matching
    // request beyond the requested window must exclude the earlier event.
    for (id, tag, time, group, msg) in [
        ("a", "r1", bucket, "same", "Upstream unavailable"),
        ("b", "r2", bucket, "same", "Upstream unavailable"),
        ("c", "r3", bucket, "old", "Stale sample"),
        ("d", "r3", now + 1_000_000, "new", "Future sample"),
    ] {
        sqlx::query("INSERT INTO monitor_imported_errors(id,request_tag,created_us,group_id,platform,model,category,
            upstream_affected,upstream_attempts,sample_category,sample_kind,sample_status,sample_upstream,sample_message,sample_tag,sample_has_request)
            VALUES(?,?,?,'g','openai','gpt-5','upstream_5xx',1,1,'upstream_5xx','upstream_error',502,503,?,?,1)")
            .bind(id).bind(tag).bind(time).bind(msg).bind(group).execute(&mut db).await?;
    }
    let result = load(&mut db, "model=gpt-5", true)
        .await
        .map_err(|_| anyhow::anyhow!("admin read failed"))?;
    assert_eq!(result["items"][0]["count"], 8);
    assert_eq!(
        result["items"][0]["details"],
        json!([{"platform":"openai","model":"gpt-5","error_type":"upstream_error",
        "status_code":502,"upstream_status_code":503,"message":"Upstream unavailable","count":2}])
    );
    assert!(result["items"][1].get("details").is_none());
    Ok(())
}

#[test]
fn sample_masks_repeated_markers_and_suppresses_structured_bodies() {
    use crate::channel_monitor::sample::monitor_sample;
    assert_eq!(
        monitor_sample("Denied Bearer fixture-token, sk-fixture-one sk-fixture-two"),
        "Denied Bearer ****, sk-**** sk-****"
    );
    assert_eq!(
        monitor_sample("Provider said {\"message\":\"fixture\"}"),
        "[redacted]"
    );
    assert_eq!(monitor_sample("proxy_key: fixture"), "[redacted]");
    assert_eq!(monitor_sample("Gateway\ntimeout"), "Gateway timeout");
    let text = "错".repeat(81);
    assert_eq!(monitor_sample(&text), format!("{}…", "错".repeat(80)));
}
