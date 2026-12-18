use super::*;
use sqlx::Connection;

#[test]
fn resumes_without_skipping_the_downtime_window() {
    let now = 200 * DAY;
    let through = now - 9 * HOUR;
    let cursor = Cursor {
        data_through_us: Some(through),
        backfill_cursor_us: Some(now - 30 * DAY),
    };
    let w = window(&cursor, Pass::Recent, now, HOUR).unwrap();
    assert_eq!((w.start, w.end), (through, through + 2 * HOUR));
    let history = window(&cursor, Pass::History, now, HOUR).unwrap();
    assert_eq!(history.end, now - 30 * DAY);
    assert_eq!(history.start, now - 31 * DAY);
}

#[tokio::test]
async fn minute_and_hour_rewrites_preserve_counts_and_histograms() -> anyhow::Result<()> {
    let mut db = SqliteConnection::connect("sqlite::memory:").await?;
    sqlx::raw_sql(include_str!(
        "../../../migrations/0283_channel_monitor_history.sql"
    ))
    .execute(&mut db)
    .await?;
    // These fixtures provide only the columns consumed by the immutable legacy projection.
    sqlx::raw_sql(r#"CREATE TABLE groups(id TEXT,platform TEXT);
        CREATE TABLE legacy_usage_history(id TEXT,user_id TEXT,group_id TEXT,measured_us INTEGER,
          source_account_platform TEXT,raw_model TEXT,original_requested_model TEXT,raw_kind INTEGER,
          actual_cost TEXT,input_tokens INTEGER,output_tokens INTEGER,cache_create INTEGER,cache_read INTEGER,
          duration_ms INTEGER,doc TEXT);
        CREATE TABLE monitor_imported_errors(id TEXT,request_tag TEXT,created_us INTEGER,user_id TEXT,group_id TEXT,
          platform TEXT,model TEXT,category TEXT,upstream_affected INTEGER,upstream_attempts INTEGER);
        INSERT INTO groups VALUES('g','composite');
        INSERT INTO legacy_usage_history VALUES
          ('a','u','g',1000000,'openai','r','m',1,'0.0000000001',4,1,2,1,51,'{"request_id":"q","first_token_ms":0}'),
          ('b','u','g',2000000,'openai','r','m',1,'1',3,2,0,0,102,'{"request_id":"q","first_token_ms":51}'),
          ('c','u','g',3000000,'openai','r','m',6,'1',1,0,0,0,NULL,'{"request_id":"test"}'),
          ('d','u','g',4000000,'openai','r','m',1,'0',8,8,0,0,60,'{}');
        INSERT INTO monitor_imported_errors VALUES
          ('e','one',30000000,NULL,'g','openai','m','authentication',0,0),
          ('f','one',31000000,'u','g','openai','m','upstream_5xx',1,2),
          ('j','two',32000000,NULL,'g','openai','m','internal',0,0);"#).execute(&mut db).await?;
    for _ in 0..2 {
        let mut tx = db.begin().await?;
        rollups::clear(&mut tx, 0, HOUR).await?;
        minute::rebuild(&mut tx, true, 0, HOUR, HOUR).await?;
        rollups::rebuild(&mut tx, 0, HOUR, HOUR).await?;
        tx.commit().await?;
    }
    for seconds in [60, 300, 3600] {
        let row:(i64,i64,i64,i64,i64,i64)=sqlx::query_as(
            "SELECT success_requests,error_requests,upstream_attempt_count,input_tokens,ttft_count,duration_sum_ms
             FROM monitor_metrics WHERE bucket_seconds=? AND model='m'").bind(seconds).fetch_one(&mut db).await?;
        assert_eq!(row, (1, 2, 2, 8, 2, 153));
        let owned:i64=sqlx::query_scalar("SELECT error_requests FROM monitor_user_metrics WHERE bucket_seconds=? AND user_id='u'")
            .bind(seconds).fetch_one(&mut db).await?;
        assert_eq!(owned, 1);
        let samples:Vec<(i64,i64)>=sqlx::query_as("SELECT upper_bound_ms,sample_count FROM monitor_latency_histograms
            WHERE bucket_seconds=? AND metric='ttft' AND user_id='00000000-0000-0000-0000-000000000000' ORDER BY upper_bound_ms")
            .bind(seconds).fetch_all(&mut db).await?;
        assert_eq!(samples, vec![(50, 1), (100, 1)]);
        let categories:Vec<String>=sqlx::query_scalar("SELECT error_category FROM monitor_error_metrics WHERE bucket_seconds=? ORDER BY error_category")
            .bind(seconds).fetch_all(&mut db).await?;
        assert_eq!(categories, ["internal", "upstream_5xx"]);
    }
    Ok(())
}
