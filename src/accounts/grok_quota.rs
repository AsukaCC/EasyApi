/// Receives the lowercased model ID after stripping xai/, x-ai/ or grok/.
pub(crate) fn grok_canonical(id: &str) -> &str {
    text_alias(id).unwrap_or(id)
}

fn strip_text_prefix(raw: &str) -> &str {
    let raw = raw.trim();
    if let Some((prefix, id)) = raw.split_once('/')
        && ["xai", "x-ai", "grok"]
            .iter()
            .any(|p| prefix.eq_ignore_ascii_case(p))
    {
        return id.trim();
    }
    raw
}

pub(super) fn mapped_text_model(raw: &str) -> &str {
    let id = strip_text_prefix(raw);
    text_alias(&id.to_ascii_lowercase()).unwrap_or(id)
}

pub(super) fn known_text_model(raw: &str) -> bool {
    text_alias(&strip_text_prefix(raw).to_ascii_lowercase()).is_some()
}

fn text_alias(id: &str) -> Option<&'static str> {
    Some(match id {
        "grok" | "grok-latest" | "grok-4.5" | "grok-4.5-latest" | "grok-build-latest" => "grok-4.5",
        "grok-4.6" | "grok-4.6-latest" => "grok-4.6",
        "grok-4.3" | "grok-4.3-latest" => "grok-4.3",
        "grok-4.7" | "grok-4.7-latest" => "grok-4.7",
        "grok-3-mini" => "grok-3-mini",
        "grok-3-mini-fast" => "grok-3-mini-fast",
        "grok-build" | "grok-build-0.1" => "grok-build-0.1",
        "grok-composer" | "composer-2.5" | "grok-composer-2.5-fast" => "grok-composer-2.5-fast",
        "grok-4.20-reasoning" | "grok-4.20-0309-reasoning" => "grok-4.20-0309-reasoning",
        "grok-4.20-non-reasoning" | "grok-4.20-0309-non-reasoning" => {
            "grok-4.20-0309-non-reasoning"
        }
        "grok-4.20-multi-agent" | "grok-4.20-multi-agent-latest" | "grok-4.20-multi-agent-0309" => {
            "grok-4.20-multi-agent-0309"
        }
        _ => return None,
    })
}

use super::dto::{Object, PrivateFields};
use axum::http::HeaderMap;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

const SNAPSHOT: &str = "grok_usage_snapshot";
fn stamp(unix: i64) -> Option<String> {
    Some(DateTime::from_timestamp(unix, 0)?.to_rfc3339_opts(SecondsFormat::Secs, true))
}
fn reset(raw: &str, now: i64) -> Option<i64> {
    let value = if let Ok(n) = raw.parse::<i64>() {
        match n {
            1_000_000_000_000.. => n / 1000,
            1_000_000_000.. => n,
            _ => now.checked_add(n)?,
        }
    } else if let Ok(date) = raw.parse::<DateTime<Utc>>() {
        date.timestamp()
    } else {
        now.checked_add(
            i64::try_from(
                crate::gemini_config::positive_duration(raw)
                    .ok()?
                    .as_secs()
                    .max(1),
            )
            .ok()?,
        )?
    };
    DateTime::from_timestamp(value, 0).map(|_| value)
}
pub(super) mod admin;
pub(crate) mod billing;
pub(super) mod diagnostics;
mod failure;
pub(crate) mod free;
pub(crate) use failure::content_rejection;
pub(crate) mod import_probe;
pub(crate) mod passive;
pub(crate) mod rejection;
pub(super) mod snapshot;
pub(crate) mod team;
pub(crate) mod usage;
use failure::Failure;
pub(super) struct Report {
    pub now: i64,
    pub status: u16,
    snapshot: Option<Object>,
    failure: Failure,
}
pub(super) struct Changes {
    pub rate: Option<i64>,
    pub clear_rate: bool,
    pub temp: Option<(i64, &'static str)>,
    pub snapshot: Option<Object>,
}

// Only limits observed on grok-4.5 Responses (including dated variants)
// distinguish a Heavy subscription from the provider's generic paid label.
fn window_plan(snapshot: &Value) -> Option<&'static str> {
    let model = strip_text_prefix(snapshot["model"].as_str()?).to_ascii_lowercase();
    if model != "grok-4.5" && !model.starts_with("grok-4.5-") {
        return None;
    }
    let requests = snapshot["requests"]["limit"].as_i64();
    let tokens = snapshot["tokens"]["limit"].as_i64();
    if requests.is_none() && tokens.is_none() {
        return None;
    }
    Some(
        if requests.is_some_and(|n| n >= 8_300) || tokens.is_some_and(|n| n >= 53_000_000) {
            "supergrok_heavy"
        } else {
            "supergrok"
        },
    )
}

fn saved_window_plan(snapshot: &Value) -> Option<&'static str> {
    match super::refresh::grok::normalize_tier(snapshot["plan_from_45_responses"].as_str()?)
        .as_deref()
    {
        Some("supergrok") => Some("supergrok"),
        Some("supergrok_heavy") => Some("supergrok_heavy"),
        _ => None,
    }
}

impl Report {
    pub fn read(
        headers: &HeaderMap,
        status: u16,
        now: i64,
        model: &str,
        secret: &impl Fn(&str) -> bool,
    ) -> Self {
        let read = |name: &str| {
            headers
                .get(name)?
                .to_str()
                .ok()
                .map(str::trim)
                .filter(|v| !v.is_empty() && v.len() <= 256 && !secret(v))
        };
        let mut raw = Object::new();
        let mut snap = Object::new();
        for kind in ["requests", "tokens"] {
            let mut window = Object::new();
            for key in ["limit", "remaining", "reset"] {
                for prefix in ["x-ratelimit", "x-rate-limit"] {
                    let name = format!("{prefix}-{key}-{kind}");
                    let Some(value) = read(&name) else { continue };
                    let number = if key == "reset" {
                        reset(value, now)
                    } else {
                        value.parse().ok()
                    };
                    if let Some(n) = number {
                        raw.insert(name, value.into());
                        let field = if key == "reset" { "reset_unix" } else { key };
                        if !window.contains_key(field) {
                            window.insert(field.into(), n.into());
                            if key == "reset" {
                                window.insert("reset_at".into(), json!(stamp(n)));
                            }
                        }
                    }
                }
            }
            if !window.is_empty() {
                snap.insert(kind.into(), window.into());
            }
        }
        if let Some(v) = read("retry-after")
            && let Some(n) = super::cooldown::retry_after_seconds(v, now)
        {
            raw.insert("retry-after".into(), v.into());
            snap.insert("retry_after_seconds".into(), n.into());
        }
        for (field, aliases) in [
            (
                "subscription_tier",
                &[
                    "xai-subscription-tier",
                    "x-subscription-tier",
                    "x-xai-subscription-tier",
                    "x-xai-user-tier",
                    "xai-user-tier",
                    "xai-tier",
                    "x-user-tier",
                    "x-plan-tier",
                    "x-subscription-plan",
                ][..],
            ),
            (
                "entitlement_status",
                &[
                    "xai-entitlement-status",
                    "x-entitlement-status",
                    "x-xai-entitlement-status",
                    "x-xai-user-entitlement-status",
                    "x-user-entitlement-status",
                ][..],
            ),
        ] {
            for &name in aliases {
                if let Some(v) = read(name).filter(|v| {
                    v.len() <= 64
                        && v.chars().all(|c| c.is_alphanumeric() || " _-".contains(c))
                        && crate::monitor_sample(v) == *v
                }) {
                    raw.insert(name.into(), v.into());
                    snap.entry(field).or_insert_with(|| v.into());
                }
            }
        }
        let observed = !raw.is_empty();
        let snapshot = (observed || status == 429).then(|| {
            if observed {
                snap.insert("last_headers_seen_at".into(), json!(stamp(now)));
                snap.insert("headers".into(), raw.into());
            }
            snap.insert("headers_observed".into(), observed.into());
            snap.insert("updated_at".into(), json!(stamp(now)));
            snap.insert("status_code".into(), status.into());
            snap.insert("model".into(), mapped_text_model(model).into());
            snap
        });
        Self {
            now,
            status,
            snapshot,
            failure: Failure::None,
        }
    }

    pub fn changes(
        &self,
        oauth: bool,
        fields: &PrivateFields,
        previous: Option<(i64, i64)>,
    ) -> Changes {
        let now = self.now;
        let mut snapshot = self.snapshot.clone().map(Value::Object);
        let mut rate = None;
        if let Some(s) = snapshot.as_mut() {
            let mut exhausted = false;
            rate = s["retry_after_seconds"]
                .as_i64()
                .filter(|n| *n > 0)
                .and_then(|n| now.checked_add(n))
                .filter(|n| stamp(*n).is_some());
            for key in ["requests", "tokens"] {
                if s[key]["remaining"].as_i64().is_some_and(|n| n <= 0) {
                    exhausted = true;
                    rate = rate.max(s[key]["reset_unix"].as_i64().filter(|n| *n > now));
                }
            }
            if exhausted || self.status == 429 {
                rate = rate.or(Some(now + 120));
            }
            if oauth
                && self.status == 429
                && let Some((start, end)) = previous
                && end <= now
                && end >= now - 3600
                && start < end
            {
                let wait = match end.saturating_sub(start) {
                    1800.. => 3600,
                    600.. => 1800,
                    _ => 600,
                };
                rate = rate.max(Some(now + wait));
            }
            if let Some(end) = rate {
                for key in ["requests", "tokens"] {
                    if s[key]["remaining"].as_i64().is_some_and(|n| n <= 0)
                        && s[key]["reset_unix"].as_i64().is_none_or(|t| t <= now)
                    {
                        s[key]["reset_unix"] = end.into();
                        s[key]["reset_at"] = json!(stamp(end));
                    }
                }
            }
            if let Some(plan) = window_plan(s) {
                s["plan_from_45_responses"] = plan.into();
                s["plan_from_45_responses_at"] = s["last_headers_seen_at"]
                    .as_str()
                    .filter(|at| !at.trim().is_empty())
                    .map(Value::from)
                    .unwrap_or_else(|| s["updated_at"].clone());
            } else if let Some(old) = fields.extra.as_ref().and_then(|e| e.get(SNAPSHOT))
                && let Some(plan) = saved_window_plan(old)
            {
                s["plan_from_45_responses"] = plan.into();
                if let Some(at) = old["plan_from_45_responses_at"]
                    .as_str()
                    .map(str::trim)
                    .filter(|at| DateTime::parse_from_rfc3339(at).is_ok())
                {
                    s["plan_from_45_responses_at"] = at.into();
                }
            }
        }
        let temp = match self.failure {
            Failure::Temporary(secs, reason) => Some((now + secs, reason)),
            Failure::Free if rate.is_none() => Some((now + 600, "grok free usage exhausted")),
            Failure::Spending => {
                let billing = fields
                    .extra
                    .as_ref()
                    .and_then(|e| e.get("grok_billing_snapshot"));
                let end = ["period_end", "billing_period_end"].iter().find_map(|k| {
                    billing?[*k]
                        .as_str()?
                        .parse::<DateTime<Utc>>()
                        .ok()
                        .map(|t| t.timestamp())
                        .filter(|t| *t > now)
                });
                rate = rate.max(Some(end.unwrap_or(now + 600)));
                None
            }
            _ => None,
        };
        Changes {
            rate,
            clear_rate: rate.is_none()
                && oauth
                && previous.is_some()
                && (200..300).contains(&self.status),
            temp,
            snapshot: snapshot.and_then(|v| {
                if let Value::Object(m) = v {
                    Some(m)
                } else {
                    None
                }
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    fn account() -> PrivateFields {
        serde_json::from_value(json!({"credentials":{},"extra":{"grok_billing_snapshot":{"period_end":"2030-01-01T00:00:00Z"},"grok_usage_snapshot":{"plan_from_45_responses":"SuperGrokHeavy","plan_from_45_responses_at":" 2026-11-01T00:00:00Z "}}})).unwrap()
    }
    #[test]
    fn reset_order_and_previous_plan_survive_a_different_model() {
        let now = 1_800_000_000;
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-rate-limit-remaining-requests", "0"),
            ("x-ratelimit-reset-requests", "500ms"),
            ("x-ratelimit-remaining-tokens", "0"),
            ("x-ratelimit-reset-tokens", "3m2s"),
            ("retry-after", "60"),
            ("x-subscription-tier", "synthetic-secret"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        let report = Report::read(&headers, 429, now, "grok-4.7", &|v| v == "synthetic-secret");
        let changes = report.changes(true, &account(), Some((now - 720, now - 60)));
        assert_eq!(changes.rate, Some(now + 1800));
        let snapshot = Value::Object(changes.snapshot.unwrap());
        assert_eq!(snapshot["requests"]["reset_unix"], now + 1);
        assert_eq!(snapshot["tokens"]["reset_unix"], now + 182);
        assert_eq!(snapshot["plan_from_45_responses"], "supergrok_heavy");
        assert_eq!(
            snapshot["plan_from_45_responses_at"],
            "2026-11-01T00:00:00Z"
        );
        assert!(!snapshot.to_string().contains("synthetic-secret"));
        headers.insert("x-ratelimit-limit-requests", "8300".parse().unwrap());
        let current = Report::read(&headers, 200, now, "xai/grok-latest", &|_| false).changes(
            false,
            &account(),
            None,
        );
        assert_eq!(
            current.snapshot.unwrap()["plan_from_45_responses_at"],
            json!(stamp(now))
        );
    }
    #[test]
    fn empty_quota_content_refusal_and_account_denial_have_distinct_effects() {
        let now = 1_800_000_000;
        for (status, raw, rate, temp) in [
            (429, "", Some(now + 120), None),
            (403, r#"{"error":{"reason":"content_policy"}}"#, None, None),
            (
                403,
                r#"{"error":{"code":"account_suspended","message":"request blocked by policy"}}"#,
                None,
                Some(now + 1800),
            ),
            (
                400,
                "used all the included free usage",
                None,
                Some(now + 600),
            ),
            (402, "run out of credits", Some(1_893_456_000), None),
            (500, "internal error", None, Some(now + 120)),
        ] {
            let mut report = Report::read(&HeaderMap::new(), status, now, "grok-4.5", &|_| false);
            report.classify_failure(raw);
            let changes = report.changes(true, &account(), None);
            assert_eq!((changes.rate, changes.temp.map(|(t, _)| t)), (rate, temp));
        }
    }
}

pub(crate) fn native_search_call(item: &Value) -> bool {
    let kind = item["type"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match kind.as_str() {
        "web_search_call" | "x_search_call" | "tool_search_call" => true,
        "function_call" | "custom_tool_call" => {
            let id = item["call_id"].as_str().unwrap_or("");
            kind == "custom_tool_call" && (id.starts_with("xs_") || id.starts_with("as_"))
                || matches!(
                    item["name"]
                        .as_str()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "web_search" | "x_search" | "tool_search"
                )
        }
        _ => false,
    }
}
