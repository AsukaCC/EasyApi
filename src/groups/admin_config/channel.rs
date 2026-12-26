// Channel and group editors share numeric fields but use different defaults and response shapes.
use super::Pricing;
use chrono::{NaiveTime, Timelike};

impl Pricing {
    pub(crate) fn channel_platform(&self) -> &str {
        &self.platform
    }

    pub(crate) fn has_token_intervals(&self) -> bool {
        matches!(self.billing_mode.as_str(), "" | "token")
            && self.price_intervals().next().is_some()
    }

    pub(crate) fn time_multiplier(&self, unix_seconds: i64) -> Option<&serde_json::Number> {
        let config = self.time_pricing.as_ref()?;
        let zone = config.timezone.parse::<chrono_tz::Tz>().ok()?;
        let second = chrono::DateTime::from_timestamp(unix_seconds, 0)?
            .with_timezone(&zone)
            .num_seconds_from_midnight();
        config.periods.as_ref()?.iter().find_map(|p| {
            (wall_second(&p.start_time, false)? <= second
                && second < wall_second(&p.end_time, true)?)
            .then_some(&p.multiplier)
        })
    }
}

fn wall_second(value: &str, end: bool) -> Option<u32> {
    if end && matches!(value, "00:00" | "00:00:00") {
        return Some(86400);
    }
    let layout = match value.len() {
        5 => "%H:%M",
        8 => "%H:%M:%S",
        _ => return None,
    };
    let t = NaiveTime::parse_from_str(value, layout).ok()?;
    (t.format(layout).to_string() == value && t.second() < 60)
        .then(|| t.num_seconds_from_midnight())
}
