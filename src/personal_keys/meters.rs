use super::{Error, Result};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use serde_json::{Number, Value, json};

#[derive(sqlx::FromRow)]
pub(super) struct Meters {
    pub quota_used: String,
    usage_5h: String,
    usage_1d: String,
    usage_7d: String,
    window_5h_us: Option<i64>,
    window_1d_us: Option<i64>,
    window_7d_us: Option<i64>,
}
fn points(raw: &str) -> Result<Number> {
    raw.parse::<Number>()
        .ok()
        .and_then(|n| crate::groups::key_limit(&n))
        .ok_or(Error::Storage)
}
impl Meters {
    pub fn write_dto(&self, out: &mut Value, now: DateTime<Utc>) -> Result<()> {
        out["quota_used"] = json!(points(&self.quota_used)?);
        for (name, us, hours, usage) in [
            ("5h", self.window_5h_us, 5, &self.usage_5h),
            ("1d", self.window_1d_us, 24, &self.usage_1d),
            ("7d", self.window_7d_us, 168, &self.usage_7d),
        ] {
            let start = us
                .map(|us| DateTime::from_timestamp_micros(us).ok_or(Error::Storage))
                .transpose()?;
            let end = start
                .map(|d| {
                    d.checked_add_signed(TimeDelta::hours(hours))
                        .ok_or(Error::Storage)
                })
                .transpose()?;
            out[format!("window_{name}_start")] =
                json!(start.map(|t| t.to_rfc3339_opts(SecondsFormat::Micros, true)));
            let n = points(usage)?;
            out[format!("usage_{name}")] = if let Some(t) = end.filter(|t| *t > now) {
                out[format!("reset_{name}_at")] =
                    json!(t.to_rfc3339_opts(SecondsFormat::Micros, true));
                json!(n)
            } else {
                json!(0)
            };
        }
        Ok(())
    }
}
