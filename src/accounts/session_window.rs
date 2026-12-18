use axum::http::HeaderMap;
use chrono::{DateTime, Timelike, Utc};
use chrono_tz::Tz;
use std::time::SystemTime;
mod fable;
mod usage;
pub(super) use usage::merge as merge_readings;

const HOUR: i64 = 3600 * 1_000_000;

#[derive(sqlx::FromRow)]
struct Previous {
    start_us: Option<i64>,
    end_us: Option<i64>,
    envelope: Vec<u8>,
    updated_at: String,
}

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

pub(crate) async fn observe(
    store: &crate::Store,
    id: &str,
    credential_tag: &[u8],
    headers: &HeaderMap,
    zone: Tz,
) -> super::Result<()> {
    let status = headers
        .get("anthropic-ratelimit-unified-5h-status")
        .and_then(|h| h.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 20);
    let updates = usage::readings(headers);
    if status.is_none() && updates.is_empty() {
        return Ok(());
    }
    let now = DateTime::<Utc>::from(SystemTime::now());
    let observed = now.timestamp_micros();
    let reset = headers
        .get("anthropic-ratelimit-unified-5h-reset")
        .and_then(|h| h.to_str().ok())
        .and_then(|value| reset_us(value, observed));
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let previous = sqlx::query_as::<_, Previous>(
        "SELECT w.start_us,w.end_us,d.envelope,d.updated_at FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         LEFT JOIN current_account_session_windows w ON w.account_id=a.id
         WHERE a.id=? AND a.deleted_at IS NULL AND d.credential_tag=? AND (d.passive_observed_us IS NULL OR d.passive_observed_us<=?)")
        .bind(id).bind(credential_tag).bind(observed).fetch_optional(&mut *tx).await?;
    let Some(previous) = previous else {
        return Ok(());
    };
    let (mut start, mut end) = (previous.start_us, previous.end_us);
    let mut rollover = false;
    if let Some(status) = status {
        let expired = end.is_none_or(|stamp| stamp < observed);
        if let Some(reset) = reset {
            if expired || Some(reset) != end {
                start = Some(reset - 5 * HOUR);
                end = Some(reset);
                rollover = expired;
            }
        } else if expired && matches!(status, "allowed" | "allowed_warning") {
            let local = now.with_timezone(&zone);
            let hour =
                (now.timestamp() - i64::from(local.minute() * 60 + local.second())) * 1_000_000;
            start = Some(hour);
            end = Some(hour + 5 * HOUR);
            rollover = true;
        }
        save(&mut tx, id, observed, start, end, status).await?;
    }
    if rollover || !updates.is_empty() {
        let mut private = super::crypto::open(&store.1, id, &previous.envelope)?;
        let extra = private.extra.get_or_insert_with(Default::default);
        usage::merge(extra, updates, rollover, now);
        if fable::recovered(headers) {
            recover_fable(&mut tx, id, extra, now).await?;
        }
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(super::crypto::seal(&store.1, id, &private)?)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        super::weekly::save(&mut tx, id, private.extra.as_ref(), &previous.updated_at).await?;
    }
    sqlx::query("UPDATE upstream_account_data SET passive_observed_us=? WHERE account_id=?")
        .bind(observed)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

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
