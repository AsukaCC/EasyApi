#[cfg(test)]
use axum::http::HeaderMap;
#[cfg(test)]
use chrono::{DateTime, Utc};
#[cfg(test)]
mod fable;
#[cfg(test)]
mod usage;
#[cfg(test)]
pub(super) use usage::merge as merge_readings;

#[cfg(test)]
const HOUR: i64 = 3600 * 1_000_000;

#[cfg(test)]
fn reset_us(raw: &str, now: i64) -> Option<i64> {
    let mut seconds = raw.parse::<i64>().ok()?;
    if seconds > 100_000_000_000 {
        seconds /= 1000;
    }
    let end = seconds.checked_mul(1_000_000)?;
    (now - 5 * HOUR..=now + 168 * HOUR)
        .contains(&end)
        .then_some(end)
}

#[cfg(test)]
pub(super) async fn recover_fable(
    db: &mut sqlx::SqliteConnection,
    id: &str,
    extra: &mut serde_json::Map<String, serde_json::Value>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let observed = now.timestamp_micros();
    let accepted = sqlx::query("UPDATE upstream_account_data SET
                fable_limit_until=CASE WHEN fable_limit_until<=? THEN fable_limit_until END,
                fable_observed_us=? WHERE account_id=? AND (fable_observed_us IS NULL OR fable_observed_us<=?)")
                .bind(now.timestamp()).bind(observed).bind(id).bind(observed).execute(db).await?;
    if accepted.rows_affected() == 1 {
        fable::clear_snapshot(extra, now);
    }
    Ok(())
}

pub(super) async fn save(
    db: &mut sqlx::SqliteConnection,
    id: &str,
    observed: i64,
    start: Option<i64>,
    end: Option<i64>,
    status: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO account_session_samples(account_id,observed_us,start_us,end_us,status) VALUES(?,?,?,?,?)
        ON CONFLICT(account_id) DO UPDATE SET observed_us=excluded.observed_us,start_us=excluded.start_us,end_us=excluded.end_us,status=excluded.status
        WHERE excluded.observed_us>=account_session_samples.observed_us")
        .bind(id).bind(observed).bind(start).bind(end).bind(status).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_seconds_and_millis_within_the_observation_window() {
        let now = 1_800_000_000_000_000;
        assert_eq!(reset_us("1800000001", now), Some(now + 1_000_000));
        assert_eq!(reset_us("1800000001999", now), Some(now + 1_000_000));
        assert_eq!(reset_us("1", now), None);
        assert_eq!(reset_us("9223372036854775807", now), None);
    }
}
