use super::{Result, crypto};
use crate::auth::keys::Keys;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

fn five_hour(
    end_us: Option<i64>,
    status: Option<&str>,
    util: Option<&Value>,
    now: DateTime<Utc>,
) -> Value {
    let Some(end) = end_us
        .and_then(DateTime::from_timestamp_micros)
        .filter(|end| *end > now)
    else {
        return json!({"utilization":0,"resets_at":null,"remaining_seconds":0});
    };
    let utilization = util
        .and_then(Value::as_f64)
        .map(|n| n * 100.0)
        .unwrap_or(match status {
            Some("allowed_warning") => 80.0,
            Some("rejected") => 100.0,
            _ => 0.0,
        });
    json!({"utilization":utilization,"resets_at":end,"remaining_seconds":(end-now).num_seconds()})
}

pub(crate) enum Mode {
    AnthropicPassive,
    SyntheticRefresh,
    SetupEstimate,
}

pub(crate) fn local(
    keys: &Keys,
    id: &str,
    envelope: &[u8],
    now: DateTime<Utc>,
    end_us: Option<i64>,
    status: Option<&str>,
    mode: Mode,
) -> Result<Option<Value>> {
    let private = crypto::open(keys, id, envelope)?;
    let extra = private.extra.unwrap_or_default();
    let synthetic = extra.get("synthetic_ui_test").and_then(Value::as_bool) == Some(true);
    if matches!(mode, Mode::SyntheticRefresh) && !synthetic {
        return Ok(None);
    }
    let mut info =
        json!({"five_hour":five_hour(end_us,status,extra.get("session_window_utilization"),now)});
    if matches!(mode, Mode::SetupEstimate) {
        return Ok(Some(info));
    }
    info["source"] = "passive".into();
    if let Some(sample) = extra
        .get("passive_usage_sampled_at")
        .and_then(Value::as_str)
        && let Ok(stamp) = DateTime::parse_from_rfc3339(sample)
    {
        info["updated_at"] = json!(stamp);
    }
    if synthetic
        && let Some(stats) = extra
            .get("synthetic_window_stats")
            .and_then(Value::as_object)
    {
        let integer = |key: &str| {
            stats
                .get(key)
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_f64().map(|n| n as i64))
                        .or_else(|| v.as_str()?.trim().parse().ok())
                })
                .unwrap_or(0)
        };
        info["five_hour"]["window_stats"] = json!({
            "requests":integer("requests"), "tokens":integer("tokens"), "cost":number(stats.get("cost")),
            "standard_cost":number(stats.get("standard_cost")), "user_cost":number(stats.get("user_cost"))
        });
    }
    for (field, util_key, reset_key) in [
        (
            "seven_day",
            "passive_usage_7d_utilization",
            "passive_usage_7d_reset",
        ),
        (
            "seven_day_fable",
            "passive_usage_7d_oi_utilization",
            "passive_usage_7d_oi_reset",
        ),
    ] {
        let util = number(extra.get(util_key));
        let reset = number(extra.get(reset_key));
        if util <= 0.0 && reset <= 0.0 {
            continue;
        }
        let time = (reset > 0.0)
            .then(|| DateTime::from_timestamp(reset as i64, 0))
            .flatten();
        info[field] = json!({"utilization":util*100.0,"resets_at":time,"remaining_seconds":time.map(|t|(t-now).num_seconds().max(0)).unwrap_or(0)});
    }
    Ok(Some(info))
}

pub(super) fn number(value: Option<&Value>) -> f64 {
    value
        .and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()))
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn five_hour_window_expires_and_numeric_observations_override_status() {
        let now = DateTime::from_timestamp(1000, 0).unwrap();
        assert_eq!(
            five_hour(
                Some(1_000_000_000),
                Some("rejected"),
                Some(&json!(0.9)),
                now
            ),
            json!({"utilization":0,"resets_at":null,"remaining_seconds":0})
        );
        let future = Some(1_060_000_000);
        let measured = five_hour(future, Some("rejected"), Some(&json!(0.125)), now);
        assert_eq!(measured["utilization"], 12.5);
        assert_eq!(measured["remaining_seconds"], 60);
        assert_eq!(
            five_hour(future, Some("allowed_warning"), Some(&json!("0.125")), now)["utilization"],
            80.0
        );
    }
}
