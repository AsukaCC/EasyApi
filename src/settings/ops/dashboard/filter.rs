use chrono::{DateTime, TimeDelta, Utc};
use sqlx::{
    FromRow, Sqlite,
    query::QueryAs,
    sqlite::{SqliteArguments, SqliteRow},
};

#[derive(Clone)]
pub(super) struct Filter {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub platform: String,
    pub group: Option<String>,
}
impl Filter {
    pub fn parse(raw: &str, now: DateTime<Utc>) -> Result<Self, &'static str> {
        let query = crate::usage_history::ListParams::parse(raw);
        let (start, end) = time_range(&query, now)?;
        let group = query.raw("group_id").trim();
        Ok(Self {
            start,
            end,
            platform: query.raw("platform").trim().to_owned(),
            group: if group.is_empty() {
                None
            } else {
                Some(super::super::parse_id(group).ok_or("Invalid group_id")?)
            },
        })
    }
    pub fn range(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        Self {
            start,
            end,
            ..self.clone()
        }
    }
    pub fn bucket(&self) -> (i64, &'static str) {
        let duration = self.end - self.start;
        if duration <= TimeDelta::hours(2) {
            (60, "1m")
        } else if duration <= TimeDelta::days(1) {
            (300, "5m")
        } else {
            (3600, "1h")
        }
    }
    pub fn timeline(&self) -> impl Iterator<Item = DateTime<Utc>> {
        let (seconds, _) = self.bucket();
        let floor = |time: DateTime<Utc>| time.timestamp() / seconds * seconds;
        let first = floor(self.start);
        let count = if self.start == self.end {
            0
        } else {
            (floor(self.end - TimeDelta::nanoseconds(1)) - first) / seconds + 1
        };
        (0..count).map(move |i| {
            DateTime::from_timestamp(first + i * seconds, 0).expect("bucket inside RFC3339 range")
        })
    }
    pub fn query<T>(&self, sql: &'static str) -> QueryAs<'_, Sqlite, T, SqliteArguments<'_>>
    where
        T: for<'r> FromRow<'r, SqliteRow>,
    {
        sqlx::query_as(sql)
            .bind(self.start.timestamp_micros())
            .bind(self.end.timestamp_micros())
            .bind(self.platform.to_ascii_lowercase())
            .bind(self.group.as_deref())
    }
}

pub(in crate::settings::ops) fn time_range(
    query: &crate::usage_history::ListParams<'_>,
    now: DateTime<Utc>,
) -> Result<(DateTime<Utc>, DateTime<Utc>), &'static str> {
    time_range_default(query, now, 60)
}
pub(in crate::settings::ops) fn time_range_default(
    query: &crate::usage_history::ListParams<'_>,
    now: DateTime<Utc>,
    default_minutes: i64,
) -> Result<(DateTime<Utc>, DateTime<Utc>), &'static str> {
    let value = |key| query.get(key).map(str::trim).filter(|s| !s.is_empty());
    let time = |key, problem| {
        value(key)
            .map(|v| {
                DateTime::parse_from_rfc3339(v)
                    .map(|t| t.with_timezone(&Utc))
                    .map_err(|_| problem)
            })
            .transpose()
    };
    let start = time("start_time", "Invalid start_time")?;
    let end = time("end_time", "Invalid end_time")?;
    let explicit = start.is_some() || end.is_some();
    // The Go client contract treats its year-one zero instant as an omitted endpoint.
    let nonzero =
        |t: &DateTime<Utc>| t.timestamp() != -62_135_596_800 || t.timestamp_subsec_nanos() != 0;
    let end = end.filter(nonzero).unwrap_or(now);
    let window = if explicit { None } else { value("time_range") };
    let minutes = match window {
        Some("5m") => 5,
        Some("30m") => 30,
        Some("6h") => 360,
        Some("24h") => 1440,
        Some("7d") => 7 * 1440,
        Some("30d") => 30 * 1440,
        Some("1h") => 60,
        _ => default_minutes,
    };
    let start = start
        .filter(nonzero)
        .unwrap_or_else(|| end - TimeDelta::minutes(minutes));
    if start > end {
        return Err("invalid time range: start_time must be <= end_time");
    }
    if end - start > TimeDelta::days(30) {
        return Err("invalid time range: max window is 30 days");
    }
    Ok((start, end))
}
