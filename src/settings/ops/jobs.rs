use crate::Store;
use chrono::{DateTime, Utc};
use std::time::SystemTime;

pub(super) fn now_us() -> i64 {
    DateTime::<Utc>::from(SystemTime::now()).timestamp_micros()
}

pub(super) async fn heartbeat(
    store: &Store,
    name: &str,
    start: i64,
    ended: i64,
    error: Option<&str>,
    summary: Option<String>,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO ops_job_heartbeats(job_name,last_run_us,last_success_us,last_error_us,last_error,last_duration_ms,last_result,updated_us)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(job_name) DO UPDATE SET last_run_us=excluded.last_run_us,
        last_success_us=coalesce(excluded.last_success_us,last_success_us),last_error_us=excluded.last_error_us,
        last_error=excluded.last_error,last_duration_ms=excluded.last_duration_ms,last_result=coalesce(excluded.last_result,last_result),updated_us=excluded.updated_us
        WHERE last_run_us IS NULL OR excluded.last_run_us >= last_run_us")
        .bind(name)
        .bind(start)
        .bind(error.is_none().then_some(ended))
        .bind(error.map(|_| ended))
        .bind(error)
        .bind((ended-start).max(0)/1000)
        .bind(summary)
        .bind(ended)
        .execute(&store.0).await?;
    Ok(())
}
