use super::Error;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
pub(super) struct Window {
    pub start: i64,
    pub end: i64,
    pub resolution: i64,
    pub bucket: i64,
    pub groups: Vec<String>,
    pub models: Vec<String>,
    pub platforms: Vec<String>,
}
impl Window {
    pub fn parse(query: &str) -> Result<Self, Error> {
        // The picker ignores selected dimensions for aggregation, but Gin still
        // parses and validates all supplied group IDs before entering the service.
        let mut range = None;
        let (mut groups, mut models, mut platforms) = (Vec::new(), Vec::new(), Vec::new());
        for (k, v) in form_urlencoded::parse(query.as_bytes()) {
            let parts = || v.split(',').map(str::trim).filter(|s| !s.is_empty());
            match k.as_ref() {
                "platform" => platforms.extend(parts().map(str::to_owned)),
                "model" => models.extend(parts().map(str::to_owned)),
                "range" if range.is_none() => range = Some(v.into_owned()),
                "group_id" => {
                    for id in parts() {
                        groups.push(
                            uuid::Uuid::parse_str(id)
                                .map_err(|_| Error::Invalid("invalid group_id".into()))?
                                .to_string(),
                        );
                    }
                }
                _ => (),
            }
        }
        let (span, bucket) = match range.as_deref().unwrap_or("").trim() {
            "" | "90m" => (5400, 60),
            "24h" => (86400, 3600),
            "7d" => (7 * 86400, 7200),
            "14d" => (14 * 86400, 7200),
            "30d" => (30 * 86400, 86400),
            _ => {
                return Err(Error::Invalid(format!(
                    "invalid channel monitor v2 range: {}",
                    range.unwrap_or_default()
                )));
            }
        };
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let width = bucket * 1_000_000;
        let end = if bucket == 60 {
            now
        } else {
            now.div_euclid(width) * width + width
        };
        Ok(Self {
            start: end - span * 1_000_000,
            end,
            bucket,
            groups,
            models,
            platforms,
            resolution: if bucket == 7200 { 3600 } else { bucket },
        })
    }
}

const MINUTE: i64 = 60_000_000;
const ZERO: &str = "0001-01-01T00:00:00Z";
pub(super) fn timestamp(us: i64) -> Result<String, Error> {
    chrono::DateTime::from_timestamp_micros(us)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true))
        .ok_or(Error::Storage)
}

#[derive(Default, sqlx::FromRow)]
struct Watermark {
    usage_coverage_start_us: Option<i64>,
    error_coverage_start_us: Option<i64>,
    data_through_us: Option<i64>,
    last_successful_us: Option<i64>,
    backfill_cursor_us: Option<i64>,
}

pub(super) struct Coverage {
    pub start: i64,
    pub end: i64,
    pub document: Value,
}
impl Coverage {
    pub fn minutes(&self) -> f64 {
        let span = self.end.saturating_sub(self.start);
        if span > 0 {
            span as f64 / 60_000_000.0
        } else {
            1.0
        }
    }
    pub fn hidden() -> Value {
        json!({"requested_start":ZERO,"requested_end":ZERO,"coverage_start":ZERO,"data_through":ZERO,
            "computed_at":ZERO,"aggregation_lag_seconds":0,"coverage_complete":false,"bucket_seconds":0})
    }
    pub async fn load(db: &mut SqliteConnection, w: &Window) -> Result<Self, Error> {
        let mark:Watermark=sqlx::query_as("SELECT usage_coverage_start_us,error_coverage_start_us,data_through_us,last_successful_us,backfill_cursor_us FROM monitor_watermarks WHERE id=1").fetch_optional(db).await?.unwrap_or_default();
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let (start, end, stamp, lag, complete) =
            match (mark.data_through_us, mark.last_successful_us) {
                (Some(through), Some(stamp)) => {
                    let start = w
                        .start
                        .max(mark.usage_coverage_start_us.unwrap_or(w.start))
                        .max(mark.error_coverage_start_us.unwrap_or(w.start));
                    let end = w.end.min(through);
                    (
                        start,
                        end,
                        timestamp(stamp)?,
                        now.saturating_sub(end).max(0) / 1_000_000,
                        start <= w.start,
                    )
                }
                _ => (w.end, w.start, ZERO.to_owned(), 0, false),
            };
        let mut document = json!({"requested_start":timestamp(w.start)?,"requested_end":timestamp(w.end)?,
            "coverage_start":timestamp(start)?,"data_through":timestamp(end)?,"computed_at":stamp,
            "aggregation_lag_seconds":lag,"coverage_complete":complete,"bucket_seconds":w.bucket});
        let minute = now.div_euclid(MINUTE);
        let span = 30 * 24 * 60;
        let target = minute - span;
        let oldest = mark
            .backfill_cursor_us
            .filter(|_| mark.data_through_us.is_some())
            .map(|v| v.div_euclid(MINUTE));
        if oldest.is_none_or(|v| v > target) {
            let done = (minute - oldest.unwrap_or(minute)).clamp(0, span);
            let pct = if done == 0 {
                0
            } else {
                ((done * 100 + span / 2) / span).clamp(1, 99)
            };
            document["bootstrap"] = json!({"active":true,"progress_percent":pct,
                "covered_from":oldest.map(|v|timestamp(v*MINUTE)).transpose()?.unwrap_or_else(||ZERO.into()),
                "target_start":timestamp(target*MINUTE)?});
        }
        Ok(Self {
            start,
            end,
            document,
        })
    }
}
