use super::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};

fn stamp(us: i64) -> Result<DateTime<Utc>, sqlx::Error> {
    DateTime::from_timestamp_micros(us)
        .ok_or_else(|| sqlx::Error::Protocol("invalid metric timestamp".into()))
}
async fn system(db: &mut SqliteConnection, max: u32) -> Result<Value, sqlx::Error> {
    let row=sqlx::query("SELECT * FROM ops_system_metrics WHERE window_minutes=1 AND platform IS NULL AND group_id IS NULL ORDER BY created_us DESC,id DESC LIMIT 1")
        .fetch_optional(db).await?;
    let Some(row) = row else {
        return Ok(Value::Null);
    };
    let mut snapshot = json!({"id":row.try_get::<String,_>("id")?,"created_at":stamp(row.try_get("created_us")?)?,
        "window_minutes":1,"db_max_open_conns":max,"redis_pool_size":null});
    for name in [
        "memory_used_mb",
        "memory_total_mb",
        "redis_conn_total",
        "redis_conn_idle",
        "db_conn_active",
        "db_conn_idle",
        "db_conn_waiting",
        "goroutine_count",
        "concurrency_queue_depth",
        "account_switch_count",
    ] {
        snapshot[name] = json!(row.try_get::<Option<i64>, _>(name)?);
    }
    for name in ["cpu_usage_percent", "memory_usage_percent"] {
        snapshot[name] = json!(row.try_get::<Option<f64>, _>(name)?);
    }
    for name in ["db_ok", "redis_ok"] {
        snapshot[name] = json!(row.try_get::<Option<bool>, _>(name)?);
    }
    Ok(snapshot)
}

async fn jobs(db: &mut SqliteConnection, now: DateTime<Utc>) -> Result<(Value, f64), sqlx::Error> {
    let rows = sqlx::query("SELECT * FROM ops_job_heartbeats ORDER BY job_name")
        .fetch_all(db)
        .await?;
    let mut failed = 0;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let time = |name| -> Result<_, sqlx::Error> {
            row.try_get::<Option<i64>, _>(name)?.map(stamp).transpose()
        };
        let success = time("last_success_us")?;
        let error = time("last_error_us")?;
        if error.is_some_and(|t| success.is_none_or(|s| t > s))
            || success.is_some_and(|s| now - s > chrono::TimeDelta::minutes(15))
        {
            failed += 1;
        }
        items.push(json!({"job_name":row.try_get::<String,_>("job_name")?,"last_run_at":time("last_run_us")?,
            "last_success_at":success,"last_error_at":error,"last_error":row.try_get::<Option<String>,_>("last_error")?,
            "last_duration_ms":row.try_get::<Option<i64>,_>("last_duration_ms")?,"last_result":row.try_get::<Option<String>,_>("last_result")?,
            "updated_at":stamp(row.try_get("updated_us")?)?}));
    }
    let score = if items.is_empty() {
        100.
    } else {
        100. * (1. - failed as f64 / items.len() as f64)
    };
    Ok((Value::Array(items), score))
}

fn scaled(value: f64, healthy: f64, failed: f64) -> f64 {
    ((failed - value) / (failed - healthy)).clamp(0., 1.) * 100.
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    max: u32,
    now: DateTime<Utc>,
    idle: bool,
    worst_rate: f64,
    p99: Option<i64>,
) -> (Value, Value, i64) {
    let snapshot = system(db, max).await.unwrap_or(Value::Null);
    let (jobs, job_score) = jobs(db, now).await.unwrap_or((Value::Null, 100.));
    let score = if idle {
        100
    } else {
        let business = (scaled(worst_rate * 100., 1., 10.)
            + scaled(p99.unwrap_or(0) as f64, 1000., 3000.))
            / 2.;
        // Imported cache metrics remain readable, but only SQLite serves this instance.
        let storage = if snapshot["db_ok"] == false { 0. } else { 100. };
        let compute = (scaled(
            snapshot["cpu_usage_percent"].as_f64().unwrap_or(0.),
            80.,
            100.,
        ) + scaled(
            snapshot["memory_usage_percent"].as_f64().unwrap_or(0.),
            85.,
            100.,
        )) / 2.;
        (business * 0.7 + (storage * 0.4 + compute * 0.3 + job_score * 0.3) * 0.3).round() as i64
    };
    (snapshot, jobs, score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    #[tokio::test]
    async fn imported_cache_failure_does_not_penalize_current_storage() {
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!().run(&mut db).await.unwrap();
        let now = "2026-12-24T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        sqlx::query(
            "INSERT INTO ops_system_metrics
             (id, created_us, window_minutes, db_ok, redis_ok, goroutine_count, concurrency_queue_depth)
             VALUES ('previous', ?, 1, 1, 0, 17567, 7)",
        )
        .bind(now.timestamp_micros())
        .execute(&mut db)
        .await
        .unwrap();

        let (snapshot, _, score) = read(&mut db, 12, now, false, 0., None).await;
        assert_eq!(score, 100);
        assert_eq!(snapshot["redis_ok"], false);
        assert_eq!(snapshot["goroutine_count"], 17567);
        assert_eq!(snapshot["concurrency_queue_depth"], 7);

        sqlx::query("UPDATE ops_system_metrics SET db_ok=0 WHERE id='previous'")
            .execute(&mut db)
            .await
            .unwrap();
        let (_, _, score) = read(&mut db, 12, now, false, 0., None).await;
        assert_eq!(score, 88);
    }
}
