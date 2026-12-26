//! Scoped writes are checked while holding the settings write transaction.
//! Only the public fields of each editor participate in conflict detection.
use super::Section;
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    changes: Map<String, Value>,
    expected: Map<String, Value>,
}

pub(super) fn merge(
    section: Section,
    mut current: Value,
    input: Value,
) -> Result<Option<Value>, &'static str> {
    let patch: Patch = serde_json::from_value(input).map_err(|_| "Invalid settings patch")?;
    if patch.changes.is_empty() || patch.changes.len() != patch.expected.len() {
        return Err("Invalid settings patch");
    }
    let target = if section == Section::Email {
        &mut current["alert"]
    } else {
        &mut current
    };
    for (name, value) in patch.changes {
        let expected = patch.expected.get(&name).ok_or("Missing expected value")?;
        if section != Section::Metrics && value.is_null() {
            return Err("Invalid setting value");
        }
        let stored = &target[&name];
        let same = match (section, name.as_str()) {
            (Section::Advanced, "openai_account_quota_auto_pause") => {
                let keys = ["default_threshold_5h", "default_threshold_7d"];
                if !value.as_object().is_some_and(|m| m.len() == keys.len())
                    || keys.iter().any(|key| {
                        !value[*key]
                            .as_f64()
                            .is_some_and(|r| (0.0..=1.0).contains(&r))
                    })
                {
                    return Err("Invalid quota threshold");
                }
                // Browsers encode integral ratios as 0 and 1 instead of 0.0 and 1.0.
                keys.iter()
                    .all(|key| expected[*key].as_f64() == stored[*key].as_f64())
            }
            (Section::Advanced, "data_retention") => {
                if !stored
                    .as_object()
                    .zip(value.as_object())
                    .is_some_and(|(fields, next)| {
                        fields.len() == next.len() && fields.keys().all(|key| !value[key].is_null())
                    })
                {
                    return Err("Incomplete retention settings");
                }
                if value["cleanup_enabled"] == true
                    && value["cleanup_schedule"]
                        .as_str()
                        .and_then(|s| crate::cron::Schedule::parse(s, chrono_tz::UTC))
                        .is_none()
                {
                    return Err("Invalid cleanup schedule");
                }
                stored == expected
            }
            (
                Section::Advanced,
                "auto_refresh_enabled"
                | "auto_refresh_interval_seconds"
                | "display_openai_token_stats"
                | "display_alert_events"
                | "ignore_context_canceled"
                | "ignore_no_available_accounts"
                | "ignore_insufficient_balance_errors"
                | "ignore_count_tokens_errors",
            )
            | (Section::Alert, "evaluation_interval_seconds")
            | (Section::Email, "enabled" | "recipients" | "min_severity" | "rate_limit_per_hour") => {
                stored == expected
            }
            (Section::Alert, "silencing") => {
                if !value["enabled"].is_boolean()
                    || !value["global_until_rfc3339"].is_string()
                    || !value["global_reason"].is_string()
                {
                    return Err("Incomplete silence settings");
                }
                stored == expected
            }
            (
                Section::Metrics,
                "sla_percent_min"
                | "ttft_p99_ms_max"
                | "request_error_rate_percent_max"
                | "upstream_error_rate_percent_max",
            ) => {
                (stored.is_null() && expected.is_null())
                    || stored.is_number() && stored.as_f64() == expected.as_f64()
            }
            _ => return Err("Unsupported setting"),
        };
        if !same {
            return Ok(None);
        }
        target[name] = value;
    }
    Ok(Some(current))
}
