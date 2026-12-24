//! Persist schedules using the original hourly cadence or the configured daily slots.
pub(super) mod due;
mod edit;
use super::{Error, Store};
use crate::{accounts::crypto, auth::scoped::AdminCredential};
use axum::{
    Extension,
    extract::{Path, State},
    http::StatusCode,
    response::{Response, Result},
};
use chrono::{DateTime, Duration, NaiveDate, Offset, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
pub(super) use edit::put;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqliteConnection;

use super::Options;
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Window {
    start_hour: i32,
    end_hour: i32,
    timezone: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Stored {
    #[serde(flatten)]
    options: Options,
    time_window: Option<Window>,
    tests_per_day: i64,
}

fn invalid_window(msg: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_FINGERPRINT_WINDOW", msg)
}
impl Window {
    fn full_day(zone: Tz) -> Self {
        Self {
            start_hour: 0,
            end_hour: 24,
            timezone: zone.to_string(),
        }
    }
    fn zone(&self) -> crate::accounts::Result<Tz> {
        if self.start_hour < 0 || self.end_hour > 24 || self.start_hour >= self.end_hour {
            return Err(invalid_window(
                "Test window must have 0 <= start_hour < end_hour <= 24",
            ));
        }
        self.timezone
            .parse()
            .map_err(|_| invalid_window("Select a valid test timezone"))
    }
    fn contains(&self, instant: DateTime<Utc>, zone: Tz) -> bool {
        (self.start_hour..self.end_hour).contains(&(instant.with_timezone(&zone).hour() as i32))
    }

    fn next(&self, after: DateTime<Utc>, count: i64) -> crate::accounts::Result<DateTime<Utc>> {
        let zone = self.zone()?;
        if count == 0 {
            let minute = after
                .with_second(0)
                .and_then(|t| t.with_nanosecond(0))
                .ok_or(Error::Storage)?;
            return (1..72 * 60)
                .filter_map(|i| minute.checked_add_signed(Duration::minutes(i)))
                .find(|t| t.with_timezone(&zone).minute() == 0 && self.contains(*t, zone))
                .ok_or(Error::Storage);
        }
        if !(1..=144.min(i64::from(self.end_hour - self.start_hour) * 60)).contains(&count) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "INVALID_FINGERPRINT_FREQUENCY",
                "Tests per day must be between 1 and 144, with at least one minute between tests",
            ));
        }
        let first = after.with_timezone(&zone).date_naive();
        for day in 0..4 {
            let date = first
                .checked_add_days(chrono::Days::new(day))
                .ok_or(Error::Storage)?;
            let start = local_hour(date, self.start_hour, zone).ok_or(Error::Storage)?;
            let end = local_hour(date, self.end_hour, zone).ok_or(Error::Storage)?;
            if start.with_timezone(&zone).hour() as i32 != self.start_hour || end <= start {
                continue;
            }
            let minutes = (end - start).num_minutes();
            for i in 0..count {
                let slot = start + Duration::minutes(i * minutes / count);
                if slot > after && self.contains(slot, zone) {
                    return Ok(slot);
                }
            }
        }
        Err(Error::Storage)
    }
}

// Go time.Date resolves overlaps and gaps by checking the offset at the
// nominal UTC hour, then at the UTC instant implied by that first offset.
fn local_hour(date: NaiveDate, hour: i32, zone: Tz) -> Option<DateTime<Utc>> {
    let nominal = date
        .and_hms_opt(0, 0, 0)?
        .and_utc()
        .checked_add_signed(Duration::hours(hour.into()))?;
    let offset = |t: DateTime<Utc>| {
        Duration::seconds(i64::from(
            zone.offset_from_utc_datetime(&t.naive_utc())
                .fix()
                .local_minus_utc(),
        ))
    };
    let candidate = nominal.checked_sub_signed(offset(nominal))?;
    nominal.checked_sub_signed(offset(candidate))
}

fn context(id: &str) -> String {
    format!("model-fingerprint-schedule/{id}")
}

// A successful release must not immediately run another test from a missed slot.
pub(super) async fn skip_missed(
    db: &mut SqliteConnection,
    store: &Store,
    account: &str,
    at: DateTime<Utc>,
) -> crate::accounts::Result<()> {
    let plan: Option<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT id,options FROM model_fingerprint_schedules
         WHERE account_id=? AND enabled AND next_run_us<=?",
    )
    .bind(account)
    .bind(at.timestamp_micros())
    .fetch_optional(&mut *db)
    .await?;
    let Some((id, blob)) = plan else {
        return Ok(());
    };
    // A damaged optional plan must never keep an account in cooldown.
    let Ok(stored) = crypto::open_json::<Stored>(&store.1, &context(&id), &blob) else {
        return Ok(());
    };
    let window = stored
        .time_window
        .unwrap_or_else(|| Window::full_day(chrono_tz::UTC));
    if let Ok(next) = window.next(at, stored.tests_per_day) {
        sqlx::query("UPDATE model_fingerprint_schedules SET next_run_us=? WHERE id=?")
            .bind(next.timestamp_micros())
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

async fn read(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    zone: Tz,
    now: DateTime<Utc>,
) -> crate::accounts::Result<serde_json::Value> {
    let row: Option<(String, bool, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT id,enabled,options,next_run_us FROM model_fingerprint_schedules WHERE account_id=?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    let (enabled, stored, mut next) = match row {
        Some((id, enabled, blob, us)) => {
            let stored = crypto::open_json::<Stored>(&store.1, &context(&id), &blob)?;
            (
                enabled,
                stored,
                DateTime::from_timestamp_micros(us).ok_or(Error::Storage)?,
            )
        }
        None => (
            false,
            Stored::default(),
            DateTime::from_timestamp(-62135596800, 0).ok_or(Error::Storage)?,
        ),
    };
    let legacy = stored.time_window.is_none();
    let mut window = stored.time_window.unwrap_or_else(|| Window::full_day(zone));
    if window.timezone.is_empty() {
        window.timezone = zone.to_string()
    }
    if enabled {
        let utc = Window::full_day(chrono_tz::UTC);
        let calc = if legacy { &utc } else { &window };
        let mut after = next
            .checked_sub_signed(Duration::nanoseconds(1))
            .ok_or(Error::Storage)?;
        if after < now && !calc.contains(now, calc.zone()?) {
            after = now
        }
        next = calc.next(after, stored.tests_per_day)?;
    }
    let count = if stored.tests_per_day == 0 {
        i64::from(window.end_hour) - i64::from(window.start_hour)
    } else {
        stored.tests_per_day
    };
    Ok(
        json!({"account_id":id,"enabled":enabled,"options":stored.options,"time_window":window,"tests_per_day":count,"next_run_at":next}),
    )
}

pub(super) async fn get(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    Extension(zone): Extension<Tz>,
) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let id = super::account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    super::access(&mut tx, &actor, &id, false).await?;
    let data = read(&mut tx, &store, &id, zone, super::now()).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(super::private(data))
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn validate_fingerprint_schedule(options: &serde_json::Value) -> anyhow::Result<()> {
        serde_json::from_value::<Stored>(options.clone())
            .map_err(|_| anyhow::anyhow!("invalid model fingerprint schedule options"))?;
        Ok(())
    }
    pub async fn import_fingerprint_schedule(
        &self,
        db: &mut SqliteConnection,
        account: uuid::Uuid,
        user: uuid::Uuid,
        enabled: bool,
        us: i64,
        options: &serde_json::Value,
    ) -> anyhow::Result<()> {
        let account = account.to_string();
        let user = user.to_string();
        let context = context(&account);
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(options)?);
        let sealed = crypto::seal_bytes(&self.1, &context, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot seal model fingerprint schedule"))?;
        let saved: (String,String,bool,i64,Vec<u8>) = sqlx::query_as(
            "INSERT INTO model_fingerprint_schedules(id,source_account_id,user_id,enabled,next_run_us,options)
             VALUES(?1,?1,?2,?3,?4,?5) RETURNING source_account_id,user_id,enabled,next_run_us,options"
        )
        .bind(&account).bind(&user).bind(enabled).bind(us).bind(sealed).fetch_one(db).await?;
        let (saved_account, saved_user, saved_enabled, saved_us, blob) = saved;
        let raw: serde_json::Value = crypto::open_json(&self.1, &context, &blob)
            .map_err(|_| anyhow::anyhow!("cannot read back model fingerprint schedule"))?;
        anyhow::ensure!(
            (saved_account, saved_user, saved_enabled, saved_us) == (account, user, enabled, us)
                && &raw == options,
            "model fingerprint schedule readback differs"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slots_follow_local_days_and_hourly_legacy_offsets() {
        for (zone, start_hour, end_hour, count, now, want) in [
            (
                "Asia/Kolkata",
                9,
                18,
                0,
                "2026-10-09T03:00:00Z",
                "2026-10-09T03:30:00Z",
            ),
            (
                "America/New_York",
                2,
                3,
                0,
                "2026-03-08T06:30:00Z",
                "2026-03-09T06:00:00Z",
            ),
            (
                "America/New_York",
                1,
                2,
                0,
                "2026-11-01T05:00:00Z",
                "2026-11-01T06:00:00Z",
            ),
            (
                "America/New_York",
                0,
                24,
                2,
                "2026-03-08T05:00:00Z",
                "2026-03-08T16:30:00Z",
            ),
            (
                "America/New_York",
                0,
                24,
                2,
                "2026-11-01T04:00:00Z",
                "2026-11-01T16:30:00Z",
            ),
            (
                "UTC",
                9,
                10,
                7,
                "2026-10-09T09:00:00Z",
                "2026-10-09T09:08:00Z",
            ),
        ] {
            let window = Window {
                timezone: zone.into(),
                start_hour,
                end_hour,
            };
            let slot = window.next(now.parse().unwrap(), count).ok();
            assert_eq!(slot, Some(want.parse().unwrap()), "{zone} {now}");
        }
    }
}
