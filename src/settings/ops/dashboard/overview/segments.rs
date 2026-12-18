use super::{Error, Filter};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use serde::Serialize;
use sqlx::{
    FromRow, Row, Sqlite, SqliteConnection,
    query::QueryAs,
    sqlite::{SqliteArguments, SqliteRow},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

// Interrupt the SQLite virtual machine itself. If the HTTP future is dropped,
// its weak token expires before the connection is returned to the pool.
pub(super) async fn bounded<'q, T>(
    db: &mut SqliteConnection,
    query: QueryAs<'q, Sqlite, T, SqliteArguments<'q>>,
    millis: u64,
) -> Result<Option<Vec<T>>, Error>
where
    T: Send + Unpin + for<'r> FromRow<'r, SqliteRow> + 'q,
{
    let owner = Arc::new(());
    let active = Arc::downgrade(&owner);
    let deadline = Instant::now() + Duration::from_millis(millis);
    db.lock_handle().await?.set_progress_handler(2048, move || {
        active.strong_count() == 0 || Instant::now() < deadline
    });
    let result = query.fetch_all(&mut *db).await;
    drop(owner);
    db.lock_handle().await?.remove_progress_handler();
    match result {
        Err(sqlx::Error::Database(error))
            if error.code().as_deref() == Some("9") && Instant::now() >= deadline =>
        {
            Ok(None)
        }
        result => Ok(Some(result?)),
    }
}

#[derive(Default, FromRow)]
pub(super) struct Totals {
    pub success: i64,
    pub tokens: i64,
    pub error_total: i64,
    pub limited: i64,
    pub error_sla: i64,
    pub provider: i64,
    pub provider_429: i64,
    pub provider_529: i64,
}

#[derive(Default, Clone, Copy, Serialize)]
pub(super) struct Percentiles {
    pub p50_ms: Option<i64>,
    pub p90_ms: Option<i64>,
    pub p95_ms: Option<i64>,
    pub p99_ms: Option<i64>,
    pub avg_ms: Option<i64>,
    pub max_ms: Option<i64>,
}

#[derive(Default)]
pub(super) struct Segment {
    pub totals: Totals,
    pub duration: Percentiles,
    pub ttft: Percentiles,
    samples: i64,
    pub degraded: bool,
}

impl Percentiles {
    fn combine(rows: &[Segment], ttft: bool) -> Self {
        let values = || {
            rows.iter().map(|r| {
                if ttft {
                    (r.ttft, r.samples)
                } else {
                    (r.duration, r.totals.success)
                }
            })
        };
        let weighted = |field: fn(Self) -> Option<i64>| {
            let mut sum = 0.0;
            let mut weight = 0.0;
            for (p, n) in values() {
                if n > 0
                    && let Some(v) = field(p)
                {
                    sum += v as f64 * n as f64;
                    weight += n as f64;
                }
            }
            (weight > 0.).then(|| (sum / weight).round() as i64)
        };
        Self {
            p50_ms: weighted(|p| p.p50_ms),
            p90_ms: weighted(|p| p.p90_ms),
            avg_ms: weighted(|p| p.avg_ms),
            p95_ms: values().filter_map(|(p, _)| p.p95_ms).max(),
            p99_ms: values().filter_map(|(p, _)| p.p99_ms).max(),
            max_ms: values().filter_map(|(p, _)| p.max_ms).max(),
        }
    }

    fn from_hourly(row: &SqliteRow, prefix: &str) -> Result<Self, sqlx::Error> {
        let field = |name| row.try_get(format!("{prefix}_{name}_ms").as_str());
        Ok(Self {
            p50_ms: field("p50")?,
            p90_ms: field("p90")?,
            p95_ms: field("p95")?,
            p99_ms: field("p99")?,
            avg_ms: field("avg")?,
            max_ms: field("max")?,
        })
    }
}

async fn raw(db: &mut SqliteConnection, f: &Filter) -> Result<Segment, Error> {
    #[derive(FromRow)]
    struct Counts {
        #[sqlx(flatten)]
        totals: Totals,
        unknown: i64,
    }
    let counts = f
        .query::<Counts>(scoped!("../../requests.sql"))
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::Unavailable)?;
    if counts.unknown > 0 {
        return Err(Error::Unavailable);
    }
    let mut seg = Segment {
        totals: counts.totals,
        ..Default::default()
    };
    let rows = bounded(
        db,
        f.query::<(String, i64, i64, i64, i64, i64)>(scoped!("latency.sql")),
        2000,
    )
    .await?;
    let Some(rows) = rows else {
        seg.degraded = true;
        return Ok(seg);
    };
    for (kind, p, percentile, avg, max, n) in rows {
        let target = if kind == "ttft" {
            seg.samples = n;
            &mut seg.ttft
        } else {
            &mut seg.duration
        };
        match p {
            50 => target.p50_ms = Some(percentile),
            90 => target.p90_ms = Some(percentile),
            95 => target.p95_ms = Some(percentile),
            99 => target.p99_ms = Some(percentile),
            _ => unreachable!("fixed percentile"),
        };
        target.avg_ms = Some(avg);
        target.max_ms = Some(max);
    }
    Ok(seg)
}

fn stable(f: &Filter, now: DateTime<Utc>) -> Option<Filter> {
    let floor = |v: DateTime<Utc>| v.with_minute(0)?.with_second(0)?.with_nanosecond(0);
    let mut start = floor(f.start)?;
    if start < f.start {
        start += TimeDelta::hours(1);
    }
    let end = floor(f.end.min(now - TimeDelta::minutes(5)))?;
    (start < end).then(|| f.range(start, end))
}

// None is the forced-preagg conflict. Auto retries the entire range on raw history.
pub(super) async fn read(
    db: &mut SqliteConnection,
    f: &Filter,
    now: DateTime<Utc>,
    mode: &str,
) -> Result<Option<Segment>, Error> {
    let Some(full) = stable(f, now).filter(|_| mode != "raw") else {
        return raw(db, f).await.map(Some);
    };
    let row = sqlx::query(include_str!("hourly.sql"))
        .bind(full.start.timestamp_micros())
        .bind(full.end.timestamp_micros())
        .bind(f.platform.to_ascii_lowercase())
        .bind(f.group.as_deref())
        .fetch_one(&mut *db)
        .await?;
    if row.try_get::<i64, _>("buckets")? == 0 {
        let (exists,) = full
            .query::<(bool,)>(scoped!("exists.sql"))
            .fetch_one(&mut *db)
            .await?;
        if exists {
            return if mode == "auto" {
                raw(db, f).await.map(Some)
            } else {
                Ok(None)
            };
        }
    }
    let mut segments = vec![Segment {
        totals: Totals::from_row(&row)?,
        samples: row.try_get("samples")?,
        duration: Percentiles::from_hourly(&row, "duration")?,
        ttft: Percentiles::from_hourly(&row, "ttft")?,
        degraded: false,
    }];
    for (start, end) in [(f.start, full.start), (full.end, f.end)] {
        if start < end {
            segments.push(raw(db, &f.range(start, end)).await?);
        }
    }
    let sum = |field: fn(&Totals) -> i64| {
        segments.iter().try_fold(0_i64, |n, s| {
            n.checked_add(field(&s.totals)).ok_or(Error::Unavailable)
        })
    };
    Ok(Some(Segment {
        totals: Totals {
            success: sum(|c| c.success)?,
            tokens: sum(|c| c.tokens)?,
            error_total: sum(|c| c.error_total)?,
            limited: sum(|c| c.limited)?,
            error_sla: sum(|c| c.error_sla)?,
            provider: sum(|c| c.provider)?,
            provider_429: sum(|c| c.provider_429)?,
            provider_529: sum(|c| c.provider_529)?,
        },
        duration: Percentiles::combine(&segments, false),
        ttft: Percentiles::combine(&segments, true),
        ..Default::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    #[tokio::test]
    async fn forced_and_auto_modes_use_the_same_boundaries_and_distinct_sample_weights()
    -> anyhow::Result<()> {
        let mut db = SqliteConnection::connect("sqlite::memory:").await?;
        sqlx::migrate!().run(&mut db).await?;
        sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0);
            INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'fixture',0,'0','0','0');
            INSERT INTO ops_request_manifest VALUES(1,'fixture');
            INSERT INTO ops_imported_errors VALUES
            ('head',1800000000,NULL,'openai',429,NULL,1,0,0),
            ('stable',3600000000,NULL,'openai',503,NULL,0,1,0),
            ('tail',10800000000,NULL,'openai',502,NULL,0,1,0),
            ('end',12600000000,NULL,'openai',500,NULL,0,1,0);").execute(&mut db).await?;
        let now = DateTime::from_timestamp(86_400, 0).unwrap();
        let f = Filter::parse(
            "start_time=1970-01-01T00:30:00Z&end_time=1970-01-01T03:30:00Z",
            now,
        )
        .unwrap();
        assert!(matches!(read(&mut db, &f, now, "preagg").await, Ok(None)));
        let Ok(Some(raw)) = read(&mut db, &f, now, "auto").await else {
            panic!("expected raw fallback");
        };
        assert_eq!(raw.totals.error_total, 3);
        sqlx::query("INSERT INTO ops_metrics_hourly(bucket_us,success_count,error_count_total,business_limited_count,
            error_count_sla,upstream_error_count_excl_429_529,upstream_429_count,upstream_529_count,token_consumed,
            ttft_sample_count,duration_p50_ms,ttft_p50_ms,duration_p99_ms,ttft_p99_ms,computed_us,created_us) VALUES
            (3600000000,4,1,0,1,1,0,0,20,1,100,100,120,130,0,0),
            (7200000000,6,0,0,0,0,0,0,30,4,200,200,210,220,0,0)").execute(&mut db).await?;
        let Ok(Some(merged)) = read(&mut db, &f, now, "preagg").await else {
            panic!("expected merged window");
        };
        assert_eq!(
            (
                merged.totals.success,
                merged.totals.error_total,
                merged.totals.limited,
                merged.totals.tokens
            ),
            (10, 3, 1, 50)
        );
        assert_eq!(
            (merged.duration.p50_ms, merged.ttft.p50_ms),
            (Some(160), Some(180))
        );
        assert_eq!(
            (merged.duration.p99_ms, merged.ttft.p99_ms),
            (Some(210), Some(220))
        );
        Ok(())
    }
}
