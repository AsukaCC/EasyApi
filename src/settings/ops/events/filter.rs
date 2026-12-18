use chrono::DateTime;
use std::collections::HashMap;
use uuid::Uuid;

pub(super) struct Filter {
    pub limit: i64,
    pub status: Option<String>,
    pub severity: Option<String>,
    pub email_sent: Option<bool>,
    pub cursor: Option<(i64, String)>,
    pub platform: Option<String>,
    pub group_id: Option<String>,
    pub range: Option<(i64, i64)>,
}
impl Filter {
    pub fn parse(raw: &str, now: i64) -> Result<Self, &'static str> {
        let mut params = HashMap::new();
        for (k, v) in form_urlencoded::parse(raw.as_bytes()) {
            params.entry(k).or_insert(v);
        }
        let param = |key: &str| params.get(key).map(|v| v.trim()).filter(|v| !v.is_empty());
        let limit = param("limit")
            .unwrap_or("20")
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or("Invalid limit")?
            .min(500);
        let email_sent = match param("email_sent").map(str::to_ascii_lowercase).as_deref() {
            None => None,
            Some("true" | "1") => Some(true),
            Some("false" | "0") => Some(false),
            _ => return Err("Invalid email_sent"),
        };
        let timestamp = |s: &str| {
            DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|t| t.timestamp_micros())
        };
        let id = |s: &str| Uuid::parse_str(s).ok().map(|v| v.to_string());
        let cursor = match (param("before_fired_at"), param("before_id")) {
            (None, None) => None,
            (Some(time), Some(raw)) => Some((
                timestamp(time).ok_or("Invalid before_fired_at")?,
                id(raw).ok_or("Invalid before_id")?,
            )),
            _ => return Err("before_fired_at and before_id must be provided together"),
        };
        let group_id = param("group_id")
            .map(|raw| id(raw).ok_or("Invalid group_id"))
            .transpose()?;
        const MINUTE: i64 = 60_000_000;
        const DAY: i64 = 1440 * MINUTE;
        let start = param("start_time")
            .map(|s| timestamp(s).ok_or("Invalid start_time"))
            .transpose()?;
        let end = param("end_time")
            .map(|s| timestamp(s).ok_or("Invalid end_time"))
            .transpose()?;
        let range = if start.is_some() || end.is_some() {
            let end = end.unwrap_or(now);
            let start = start.unwrap_or(end - DAY);
            if start > end {
                return Err("invalid time range: start_time must be <= end_time");
            }
            if end - start > 30 * DAY {
                return Err("invalid time range: max window is 30 days");
            }
            Some((start, end))
        } else {
            param("time_range").map(|s| {
                let duration = match s {
                    "5m" => 5 * MINUTE,
                    "30m" => 30 * MINUTE,
                    "1h" => 60 * MINUTE,
                    "6h" => 360 * MINUTE,
                    "7d" => 7 * DAY,
                    "30d" => 30 * DAY,
                    _ => DAY,
                };
                (now - duration, now)
            })
        };
        Ok(Self {
            limit,
            status: param("status").map(str::to_owned),
            severity: param("severity").map(str::to_owned),
            email_sent,
            cursor,
            platform: param("platform").map(str::to_owned),
            group_id,
            range,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unfiltered_history_and_paging() {
        let f = Filter::parse("", 0).unwrap();
        assert!(f.range.is_none());
        assert_eq!(f.limit, 20);
        assert!(Filter::parse("before_id=invalid", 0).is_err());
        let f = Filter::parse("limit=900&time_range=5m&email_sent=FALSE", 0).unwrap();
        assert_eq!(
            (f.limit, f.range, f.email_sent),
            (500, Some((-300000000, 0)), Some(false))
        );
    }
}
