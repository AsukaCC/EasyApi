mod minute;
mod rollups;
use crate::{Store, settings::channel_monitor};
use sqlx::SqliteConnection;
use std::time::{Duration, Instant, SystemTime};

pub(crate) use minute::CATEGORY;
const SECOND: i64 = 1_000_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
fn now_us() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp_micros()
}

#[derive(Default, sqlx::FromRow)]
struct Cursor {
    backfill_cursor_us: Option<i64>,
    data_through_us: Option<i64>,
}
enum Pass {
    Recent,
    History,
}
struct Window {
    start: i64,
    end: i64,
    advances_history: bool,
}
fn depth_limit(age: i64) -> i64 {
    if age < DAY {
        2 * HOUR
    } else if age < 7 * DAY {
        4 * HOUR
    } else {
        6 * HOUR
    }
}
fn window(cursor: &Cursor, pass: Pass, now: i64, chunk: i64) -> Option<Window> {
    let floor = now - 90 * DAY;
    let (Some(through), Some(oldest)) = (cursor.data_through_us, cursor.backfill_cursor_us) else {
        return matches!(pass, Pass::Recent).then_some(Window {
            start: now - 2 * HOUR,
            end: now,
            advances_history: true,
        });
    };
    match pass {
        Pass::Recent => {
            // Catch up a downtime gap in contiguous windows. Publishing a watermark
            // at now after rewriting only ten minutes would mark the gap covered.
            let start = (through.div_euclid(MINUTE) * MINUTE).clamp(floor, now - 10 * MINUTE);
            Some(Window {
                start,
                end: (start + 2 * HOUR).min(now),
                advances_history: false,
            })
        }
        Pass::History => {
            let end = (oldest.div_euclid(MINUTE) * MINUTE).min(now);
            if end <= floor {
                return None;
            }
            let mut start = end - chunk.min(depth_limit(now - end));
            if end < now - 7 * DAY {
                start = start.div_euclid(DAY) * DAY;
            }
            Some(Window {
                start: start.max(floor),
                end,
                advances_history: true,
            })
        }
    }
}
async fn archive_mode(db: &mut SqliteConnection) -> Result<Option<bool>, sqlx::Error> {
    let mode:Option<(bool,bool)>=sqlx::query_as("SELECT native_dispatch,EXISTS(
        SELECT 1 FROM legacy_usage_manifest u JOIN legacy_admin_usage_manifest a USING(singleton,source_id,records)
        JOIN monitor_error_manifest e USING(singleton,source_id))
        FROM installation WHERE singleton=1").fetch_optional(db).await?;
    Ok(match mode {
        Some((true, _)) => Some(false),
        Some((false, true)) => Some(true),
        _ => None,
    })
}

async fn recompute(
    store: &Store,
    now: i64,
    chunk: i64,
    pass: Pass,
) -> Result<Option<Window>, sqlx::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if !channel_monitor::read(&mut tx)
        .await?
        .runtime
        .channel_monitor_enabled
    {
        return Ok(None);
    }
    let Some(archive) = archive_mode(&mut tx).await? else {
        return Ok(None);
    };
    let cursor: Cursor = sqlx::query_as(
        "SELECT data_through_us,backfill_cursor_us FROM monitor_watermarks WHERE id=1",
    )
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or_default();
    let Some(w) = window(&cursor, pass, now, chunk) else {
        return Ok(None);
    };
    let stamp = now_us();
    rollups::clear(&mut tx, w.start, w.end).await?;
    minute::rebuild(&mut tx, archive, w.start, w.end, stamp).await?;
    rollups::rebuild(&mut tx, w.start, w.end, stamp).await?;
    let floor = now - 90 * DAY;
    if (cursor.backfill_cursor_us.is_some_and(|c| c <= floor) || w.start <= floor)
        && w.end.max(cursor.data_through_us.unwrap_or(w.end)) >= now - 10 * MINUTE
    {
        rollups::prune(&mut tx, now).await?;
    }
    sqlx::query("INSERT INTO monitor_watermarks(id,usage_coverage_start_us,error_coverage_start_us,data_through_us,last_successful_us,backfill_cursor_us,updated_us)
        VALUES(1,?1,?1,?2,?3,?1,?3) ON CONFLICT(id) DO UPDATE SET
        usage_coverage_start_us=max(?4,min(coalesce(usage_coverage_start_us,?1),?1)),
        error_coverage_start_us=max(?4,min(coalesce(error_coverage_start_us,?1),?1)),
        data_through_us=max(coalesce(data_through_us,?2),?2),last_successful_us=?3,
        backfill_cursor_us=min(coalesce(backfill_cursor_us,?1),?1),updated_us=?3")
        .bind(w.start).bind(w.end).bind(stamp).bind(floor).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(w))
}

async fn tick(store: &Store, owner: &str, chunk: &mut i64) -> Result<u64, sqlx::Error> {
    let mut db = store.0.acquire().await?;
    if !channel_monitor::read(&mut db)
        .await?
        .runtime
        .channel_monitor_enabled
        || archive_mode(&mut db).await?.is_none()
    {
        return Ok(60);
    }
    let interval:i64=sqlx::query_scalar("SELECT document->>'refresh_interval_seconds' FROM channel_monitor_config WHERE singleton=1").fetch_one(&mut *db).await?;
    // A stopped process releases the lease by expiry. Another instance can
    // resume from the committed cursor without resetting the backfill.
    let acquired = sqlx::query(
        "INSERT INTO monitor_aggregation_leader VALUES(1,?,unixepoch()+120)
        ON CONFLICT(singleton) DO UPDATE SET owner=excluded.owner,expires_at=excluded.expires_at
        WHERE owner=excluded.owner OR expires_at<=unixepoch()",
    )
    .bind(owner)
    .execute(&mut *db)
    .await?;
    if acquired.rows_affected() == 0 {
        return Ok(60);
    }
    drop(db);
    let now = now_us().div_euclid(MINUTE) * MINUTE;
    for pass in [Pass::Recent, Pass::History] {
        let since = Instant::now();
        let Some(w) = recompute(store, now, *chunk, pass).await? else {
            break;
        };
        if w.advances_history {
            if since.elapsed() < Duration::from_secs(15) {
                *chunk = (*chunk * 3 / 2 / MINUTE * MINUTE).min(depth_limit(now - w.start));
            }
            break;
        }
    }
    Ok(if interval == 300 { 300 } else { 60 })
}

impl Store {
    pub async fn run_channel_monitor(&self) {
        let owner = uuid::Uuid::now_v7().to_string();
        let mut chunk = HOUR;
        let mut backoff = 0;
        loop {
            let delay =
                match tokio::time::timeout(Duration::from_secs(55), tick(self, &owner, &mut chunk))
                    .await
                {
                    Ok(Ok(seconds)) => {
                        backoff = 0;
                        seconds
                    }
                    _ => {
                        chunk = (chunk / 2 / MINUTE * MINUTE).max(15 * MINUTE);
                        backoff = (backoff * 2).clamp(60, 600);
                        eprintln!("Channel monitor aggregation deferred");
                        backoff
                    }
                };
            tokio::select! {
                _=tokio::time::sleep(Duration::from_secs(delay))=>(),
                _=self.13.notified()=>(),
            }
        }
    }
}

#[cfg(test)]
mod tests;
