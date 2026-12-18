use super::{Error, Result};
use chrono::{
    DateTime, Datelike, Days, Duration, Months, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc,
};
use chrono_tz::Tz;
use std::{borrow::Cow, collections::HashMap};

pub(crate) struct Params<'a>(HashMap<Cow<'a, str>, Cow<'a, str>>);
impl<'a> Params<'a> {
    pub fn parse(raw: &'a str) -> Self {
        let mut p = HashMap::new();
        for (k, v) in form_urlencoded::parse(raw.as_bytes()) {
            p.entry(k).or_insert(v);
        }
        Self(p)
    }
    pub fn raw(&self, key: &str) -> &str {
        self.0.get(key).map(|v| v.as_ref()).unwrap_or("")
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(|v| v.as_ref())
    }
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.raw(key).trim().to_ascii_lowercase().as_str() {
            "on" | "yes" | "true" | "1" => true,
            "off" | "no" | "false" | "0" => false,
            _ => default,
        }
    }
    pub fn dashboard_filters(&self, strict_ids: bool) -> Self {
        let mut fields = self.0.clone();
        fields.retain(|k, v| match k.as_ref() {
            "user_id" | "api_key_id" | "account_id" | "group_id" => {
                !v.trim().is_empty() && (strict_ids || uuid::Uuid::parse_str(v.trim()).is_ok())
            }
            "scope"
            | "stream"
            | "billing_mode"
            | "native_compaction_v2"
            | "billing_type"
            | "request_type"
            | "upstream_model_mismatch"
            | "timezone" => true,
            _ => false,
        });
        Self(fields)
    }
    pub fn breakdown_filters(&self) -> Self {
        let mut p = self.dashboard_filters(false);
        // Breakdown handles stream independently of request_type and ignores malformed billing_type.
        p.0.remove("upstream_model_mismatch");
        p.0.remove("stream");
        if self.raw("billing_type").parse::<i8>().is_err() {
            p.0.remove("billing_type");
        }
        p
    }
}

pub(super) struct Filters {
    pub zone: Tz,
    pub key: Option<String>,
    pub group: Option<String>,
    pub model: Option<String>,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub archive: bool,
    pub kind: Option<String>,
    pub stream: Option<bool>,
    pub compaction: Option<bool>,
    pub billing: Option<i8>,
    pub mode: Option<String>,
    pub page: i64,
    pub size: i64,
    pub order: &'static str,
    pub ascending: bool,
}
fn bad(msg: &'static str) -> Error {
    Error::Http(400, "", msg)
}
pub(super) fn uuid(id: &str, msg: &'static str) -> Result<String> {
    uuid::Uuid::parse_str(id.trim())
        .map(|v| v.to_string())
        .map_err(|_| bad(msg))
}
pub(super) fn boolean(value: &str, msg: &'static str) -> Result<bool> {
    match value {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Ok(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Ok(false),
        _ => Err(bad(msg)),
    }
}
// Go time.Date first estimates the offset at wall time interpreted as UTC,
// then corrects it once. This also determines its choice within folds and gaps.
pub(crate) fn wall_instant(v: NaiveDateTime, zone: Tz) -> DateTime<Utc> {
    let offset = |dt| i64::from(zone.offset_from_utc_datetime(&dt).fix().local_minus_utc());
    let first = offset(v);
    let actual = offset(v - Duration::seconds(first));
    (v - Duration::seconds(actual)).and_utc()
}
pub(crate) fn wall(v: NaiveDateTime, zone: Tz) -> i64 {
    wall_instant(v, zone).timestamp_micros()
}
// PostgreSQL interprets local gap times using the pre-transition offset and
// fold times using the later UTC instant.
pub(crate) fn postgres_wall(local: NaiveDateTime, zone: Tz) -> Option<i64> {
    if let Some(dt) = zone.from_local_datetime(&local).latest() {
        return Some(dt.timestamp_micros());
    }
    let (_, before) = chrono_tz::GapInfo::new(&local, &zone)?.begin?;
    Some(
        local
            .checked_sub_signed(chrono::Duration::seconds(i64::from(
                before.fix().local_minus_utc(),
            )))?
            .and_utc()
            .timestamp_micros(),
    )
}
pub(crate) fn midnight(date: NaiveDate, zone: Tz) -> i64 {
    wall(date.and_hms_opt(0, 0, 0).expect("midnight"), zone)
}
// Upstream dashboard.parseTimeRange falls back independently and adds 24h to an explicit end.
pub(super) fn dashboard_range(p: &Params<'_>, zone: Tz) -> (i64, i64) {
    let today = DateTime::<Utc>::from(std::time::SystemTime::now())
        .with_timezone(&zone)
        .date_naive();
    let parse = |k: &str| {
        let s = p.raw(k);
        NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .ok()
            .filter(|d| s.len() == 10 && d.format("%Y-%m-%d").to_string() == s)
    };
    (
        midnight(parse("start_date").unwrap_or(today - Days::new(7)), zone),
        parse("end_date")
            .map(|d| midnight(d, zone) + 86_400_000_000)
            .unwrap_or_else(|| midnight(today + Days::new(1), zone)),
    )
}
pub(super) fn dashboard_dates(start: i64, end: i64, zone: Tz) -> Result<serde_json::Value> {
    let ts = |us| DateTime::from_timestamp_micros(us).ok_or(Error::Storage);
    let day = |t: DateTime<Utc>| t.with_timezone(&zone).date_naive().to_string();
    Ok(
        serde_json::json!({"start_date":day(ts(start)?),"end_date":day(ts(end)? - Duration::hours(24))}),
    )
}
impl Filters {
    pub(super) fn admin(p: &Params<'_>, default: Tz, stats: bool) -> Result<Self> {
        if !stats || (!p.raw("start_date").is_empty() && !p.raw("end_date").is_empty()) {
            return Self::parse(p, default, false);
        }
        // Admin stats use a period if either date is absent; one-sided list bounds are independent.
        let mut query = Params(p.0.clone());
        query.0.remove("start_date");
        query.0.remove("end_date");
        let period = match p.raw("period") {
            "week" => "week",
            "month" => "month",
            _ => "today",
        };
        query
            .0
            .insert(Cow::Borrowed("period"), Cow::Borrowed(period));
        Self::parse(&query, default, true)
    }
    pub fn parse(p: &Params<'_>, default: Tz, stats: bool) -> Result<Self> {
        let raw = |k: &str| p.raw(k);
        let get = |k: &str| {
            let s = raw(k).trim();
            (!s.is_empty()).then_some(s)
        };
        let key = get("api_key_id")
            .map(|s| uuid(s, "Invalid api_key_id"))
            .transpose()?;
        let group = get("group_id")
            .map(|s| uuid(s, "Invalid group_id"))
            .transpose()?;
        let kind = get("request_type").map(str::to_ascii_lowercase);
        if kind.as_deref().is_some_and(|k| {
            !matches!(
                k,
                "unknown" | "sync" | "stream" | "ws_v2" | "cyber" | "live" | "test"
            )
        }) {
            return Err(bad(
                "invalid request_type, allowed values: unknown, sync, stream, ws_v2, cyber, live, test",
            ));
        }
        let stream = if kind.is_none() {
            get("stream")
                .map(|v| boolean(v, "Invalid stream value, use true or false"))
                .transpose()?
        } else {
            None
        };
        let compaction = get("native_compaction_v2")
            .map(|v| boolean(v, "Invalid native_compaction_v2 value, use true or false"))
            .transpose()?;
        let billing = get("billing_type")
            .map(|v| v.parse::<i8>().map_err(|_| bad("Invalid billing_type")))
            .transpose()?;
        let mode = get("billing_mode").map(str::to_owned);
        if mode
            .as_deref()
            .is_some_and(|s| !matches!(s, "token" | "image" | "video" | "per_request"))
        {
            return Err(bad("Invalid billing_mode"));
        }
        let (zone, mut start, mut end) = date_range(p, default)?;
        if stats {
            let now = DateTime::<Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
            let today = now.date_naive();
            let period = raw("period");
            start.get_or_insert_with(|| match period {
                "today" => midnight(today, zone),
                "week" => wall((today - Days::new(7)).and_time(now.time()), zone),
                "month" => {
                    let prev = today.with_day(1).expect("first") - Months::new(1);
                    wall(
                        (prev + Days::new(today.day0().into())).and_time(now.time()),
                        zone,
                    )
                }
                _ => midnight(today - Days::new(7), zone),
            });
            end.get_or_insert_with(|| {
                if period.trim().is_empty() {
                    midnight(today + Days::new(1), zone)
                } else {
                    now.timestamp_micros()
                }
            });
        }
        let (page, size) = pagination(p, 1000);
        let order = match p
            .0
            .get("sort_by")
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref()
        {
            None | Some("created_at") => "m.measured_us",
            Some("model") => "m.requested_model",
            _ => "m.id",
        };
        Ok(Self {
            zone,
            key,
            group,
            model: get("model").map(str::to_owned),
            start,
            end,
            archive: false,
            kind,
            stream,
            compaction,
            billing,
            mode,
            page,
            size,
            order,
            ascending: raw("sort_order").trim().eq_ignore_ascii_case("asc"),
        })
    }
}
pub(super) fn date_range(p: &Params<'_>, default: Tz) -> Result<(Tz, Option<i64>, Option<i64>)> {
    let zone = p.raw("timezone").parse().unwrap_or(default);
    let bound = |name, end, msg| -> Result<Option<i64>> {
        let value = p.raw(name).trim();
        if value.is_empty() {
            return Ok(None);
        }
        let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| bad(msg))?;
        if value.len() != 10 || date.format("%Y-%m-%d").to_string() != value {
            return Err(bad(msg));
        }
        Ok(Some(midnight(
            if end {
                date.succ_opt().ok_or_else(|| bad(msg))?
            } else {
                date
            },
            zone,
        )))
    };
    Ok((
        zone,
        bound(
            "start_date",
            false,
            "Invalid start_date format, use YYYY-MM-DD",
        )?,
        bound("end_date", true, "Invalid end_date format, use YYYY-MM-DD")?,
    ))
}
pub(crate) fn pagination(p: &Params<'_>, cap: i64) -> (i64, i64) {
    let positive = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<i64>().ok())
            .flatten()
            .filter(|n| *n > 0)
    };
    let size = positive(if p.raw("page_size").is_empty() {
        p.raw("limit")
    } else {
        p.raw("page_size")
    })
    .filter(|v| *v <= 1000)
    .unwrap_or(20)
    .min(cap);
    (
        positive(p.raw("page")).unwrap_or(1).min(i64::MAX / size),
        size,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_local_end_day_preserves_short_and_long_days() {
        for (d, hours) in [("2026-03-08", 23), ("2026-11-01", 25)] {
            let f = Filters::parse(
                &Params::parse(&format!(
                    "start_date={d}&end_date={d}&timezone=America%2FNew_York"
                )),
                chrono_tz::UTC,
                false,
            )
            .ok()
            .unwrap();
            assert_eq!(f.end.unwrap() - f.start.unwrap(), hours * 3_600_000_000);
        }
    }
}
