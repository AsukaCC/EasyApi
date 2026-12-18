use super::*;

#[tokio::test]
async fn cleanup_respects_error_identity_cutoff_and_daily_watermark() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::open(&dir.path().join("synthetic.sqlite")).await?;
    let start = now_us();
    let cutoff = start - DAY;
    let run = Run {
        store: &store,
        owner: "worker".into(),
        started: start,
    };
    let mut db = store.0.acquire().await?;
    sqlx::query("INSERT INTO ops_evaluator_leases VALUES(?,?,?)")
        .bind(JOB)
        .bind(&run.owner)
        .bind(start + TTL)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO ops_imported_errors(id,created_us,business_limited,provider,switches) VALUES('a',?,0,0,0)")
        .bind(cutoff-1).execute(&mut *db).await?;
    sqlx::query("INSERT INTO monitor_imported_errors(id,request_tag,created_us,platform,model,category,upstream_affected,upstream_attempts)
                 VALUES('a','request',?,'test','model','other',0,0)")
        .bind(cutoff-1).execute(&mut *db).await?;
    sqlx::query("INSERT INTO ops_unowned_count_errors VALUES('b',?)")
        .bind(cutoff)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO ops_request_manifest VALUES(1,'source')")
        .execute(&mut *db)
        .await?;
    let yesterday = (start.div_euclid(DAY) - 1) * DAY;
    sqlx::query("INSERT INTO channel_monitor_histories(id,monitor_id,model,status,message,checked_us,latency_ms,ping_latency_ms)
        VALUES('p','m','sample','degraded','',?,17,NULL),('q','m','sample','error','',?,NULL,3)")
        .bind(yesterday).bind(yesterday+1).execute(&mut *db).await?;
    drop(db);

    assert_eq!(run.prune_errors(1).await?, 1);
    assert_eq!(run.prune_errors(1).await?, 0);
    assert_eq!(run.prune_errors(0).await?, 1);
    let source: String = sqlx::query_scalar("SELECT source_id FROM ops_request_manifest")
        .fetch_one(&store.0)
        .await?;
    assert_eq!(source, "source");
    run.maintain_probes().await;
    run.maintain_probes().await;
    let stats:(i64,i64,i64,i64,i64,i64,i64,i64) = sqlx::query_as("SELECT total_checks,ok_count,degraded_count,error_count,
        sum_latency_ms,count_latency,sum_ping_latency_ms,count_ping_latency FROM channel_monitor_daily_rollups WHERE day_us=?")
        .bind(yesterday).fetch_one(&store.0).await?;
    assert_eq!(stats, (2, 1, 1, 1, 17, 1, 3, 1));
    let through: i64 =
        sqlx::query_scalar("SELECT day_us FROM channel_monitor_aggregation_watermark WHERE id=1")
            .fetch_one(&store.0)
            .await?;
    assert_eq!(through, yesterday);
    Ok(())
}
