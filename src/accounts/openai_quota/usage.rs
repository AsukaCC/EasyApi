use super::{CREDITS, Object, RESET};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Usage {
    #[serde(skip)]
    pub(super) selected_credit: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    user_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    account_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    email: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    plan_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    credits: Option<Credits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rate_limit: Option<Limit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    additional_rate_limits: Vec<Additional>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rate_limit_reset_credits: Option<ResetCredits>,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    pub(super) fetched_at: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Credits {
    #[serde(deserialize_with = "crate::proxies::null_default")]
    has_credits: bool,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    unlimited: bool,
    balance: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Limit {
    #[serde(deserialize_with = "crate::proxies::null_default")]
    allowed: bool,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    limit_reached: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    primary_window: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secondary_window: Option<Window>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Window {
    #[serde(deserialize_with = "crate::proxies::null_default")]
    used_percent: f64,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    limit_window_seconds: i64,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    reset_after_seconds: i64,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    reset_at: i64,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Additional {
    #[serde(deserialize_with = "crate::proxies::null_default")]
    limit_name: String,
    #[serde(deserialize_with = "crate::proxies::null_default")]
    metered_feature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    rate_limit: Option<Limit>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct ResetCredits {
    #[serde(deserialize_with = "crate::proxies::null_default")]
    available_count: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    credits: Vec<CreditDetail>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct CreditDetail {
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(deserialize_with = "crate::proxies::null_default")]
    expires_at: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Entry {
    id: Option<String>,
    credit_id: Option<String>,
    #[serde(rename = "creditId")]
    camel_id: Option<String>,
    expires_at: Option<String>,
    #[serde(rename = "expiresAt")]
    camel_expires: Option<String>,
    reset_type: Option<String>,
    #[serde(rename = "resetType")]
    camel_type: Option<String>,
    status: Option<String>,
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

impl Usage {
    pub(super) fn merge_details(&mut self, value: &Value) {
        self.selected_credit = None;
        let count = ["available_count", "availableCount"].iter().find_map(|k| {
            let value = value.get(k)?;
            value
                .as_i64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .filter(|v| *v >= 0)
        });
        let list = if value.is_array() {
            Some(value)
        } else {
            ["credits", "rate_limit_reset_credits", "items", "data"]
                .iter()
                .filter_map(|k| value.get(k))
                .find(|v| !v.is_null())
        };
        let entries =
            list.and_then(|v| serde_json::from_value::<Vec<Option<Entry>>>(v.clone()).ok());
        if entries.is_none() && count.is_none() {
            return;
        }
        let snapshot = self
            .rate_limit_reset_credits
            .get_or_insert_with(Default::default);
        if let Some(entries) = entries {
            let mut available = 0;
            let mut candidates = Vec::new();
            snapshot.credits.clear();
            for row in entries.into_iter().flatten() {
                let kind = nonempty(row.reset_type.as_deref())
                    .or_else(|| nonempty(row.camel_type.as_deref()));
                if kind.is_some_and(|s| !s.eq_ignore_ascii_case("codex_rate_limits"))
                    || nonempty(row.status.as_deref())
                        .is_some_and(|s| !s.eq_ignore_ascii_case("available"))
                {
                    continue;
                }
                available += 1;
                if let Some(expires_at) = nonempty(row.expires_at.as_deref())
                    .or_else(|| nonempty(row.camel_expires.as_deref()))
                {
                    let id = nonempty(row.id.as_deref())
                        .or_else(|| nonempty(row.credit_id.as_deref()))
                        .or_else(|| nonempty(row.camel_id.as_deref()));
                    if let (Some(id), Ok(at)) =
                        (id, chrono::DateTime::parse_from_rfc3339(expires_at))
                    {
                        candidates.push((at, id.to_owned()));
                    }
                    snapshot.credits.push(CreditDetail {
                        expires_at: expires_at.into(),
                    });
                }
            }
            if candidates.len() as i64 == available && count.is_none_or(|n| n == available) {
                self.selected_credit = candidates
                    .into_iter()
                    .min_by_key(|(at, _)| *at)
                    .map(|(_, id)| id);
            }
            snapshot.available_count = available;
        }
        if let Some(count) = count {
            snapshot.available_count = count
        }
    }

    pub(super) fn matches(&self, source: &super::Source) -> bool {
        let matches = |key, actual: &str| {
            let expected = super::credential(source, key);
            expected.is_empty()
                || actual.trim().is_empty()
                || expected.eq_ignore_ascii_case(actual.trim())
        };
        matches("chatgpt_account_id", &self.account_id)
            && matches("email", &self.email)
            && matches("chatgpt_user_id", &self.user_id)
    }
    pub(super) fn hide_identity(&mut self) {
        self.user_id.clear();
        self.account_id.clear();
        self.email.clear();
        self.plan_type.clear();
    }

    pub(super) fn credit_snapshot(&self) -> Value {
        json!({"credits": self.credits, "fetched_at": self.fetched_at})
    }

    pub(super) fn reset_snapshot(&self) -> Option<Value> {
        self.rate_limit_reset_credits
            .as_ref()
            .filter(|r| r.available_count == 0 || !r.credits.is_empty())
            .map(|r| json!(r))
    }
}

// Rebuild the visible cache from known fields, including snapshots imported from the old service.
pub(in crate::accounts) fn project(extra: &Object, out: &mut Object) {
    #[derive(Deserialize, Serialize)]
    struct Snapshot {
        credits: Option<Credits>,
        fetched_at: i64,
    }
    if let Some(snapshot) = extra
        .get(CREDITS)
        .and_then(|v| serde_json::from_value::<Snapshot>(v.clone()).ok())
        && snapshot
            .credits
            .as_ref()
            .and_then(|c| c.balance.as_deref())
            .is_none_or(|s| s.trim().parse::<bigdecimal::BigDecimal>().is_ok())
    {
        out.insert(CREDITS.into(), json!(snapshot));
    }
    if let Some(mut reset) = extra
        .get(RESET)
        .filter(|v| v["available_count"].as_i64().is_some_and(|n| n >= 0))
        .and_then(|v| serde_json::from_value::<ResetCredits>(v.clone()).ok())
    {
        reset
            .credits
            .retain(|d| chrono::DateTime::parse_from_rfc3339(&d.expires_at).is_ok());
        out.insert(RESET.into(), json!(reset));
    }
}

impl Usage {
    pub(super) fn windows(
        &self,
        shadow: bool,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Option<Object> {
        let limit = if shadow {
            self.additional_rate_limits
                .iter()
                .find(|f| f.metered_feature == "codex_bengalfox")?
                .rate_limit
                .as_ref()?
        } else {
            self.rate_limit.as_ref()?
        };
        let primary = limit.primary_window.as_ref();
        let secondary = limit.secondary_window.as_ref();
        if primary.is_none() && secondary.is_none() {
            return None;
        }
        let short_primary = crate::accounts::openai_health::quota::primary_is_short(
            primary.map(|w| w.limit_window_seconds / 60),
            secondary.map(|w| w.limit_window_seconds / 60),
        );
        let windows = if short_primary {
            [primary, secondary]
        } else {
            [secondary, primary]
        };
        let seconds = |w: &Window| {
            if w.reset_after_seconds <= 0 && w.reset_at > 0 {
                w.reset_at.saturating_sub(now.timestamp()).max(0)
            } else {
                w.reset_after_seconds.max(0)
            }
        };
        let mut out = Object::new();
        if !shadow {
            for (name, window) in [("primary", primary), ("secondary", secondary)] {
                if let Some(w) = window {
                    out.insert(format!("codex_{name}_used_percent"), json!(w.used_percent));
                    out.insert(
                        format!("codex_{name}_window_minutes"),
                        json!(w.limit_window_seconds / 60),
                    );
                    out.insert(
                        format!("codex_{name}_reset_after_seconds"),
                        json!(seconds(w)),
                    );
                }
            }
        }
        for (name, window) in ["5h", "7d"].into_iter().zip(windows) {
            let Some(w) = window else { continue };
            out.insert(format!("codex_{name}_used_percent"), json!(w.used_percent));
            out.insert(
                format!("codex_{name}_reset_after_seconds"),
                json!(seconds(w)),
            );
            out.insert(
                format!("codex_{name}_window_minutes"),
                json!(w.limit_window_seconds / 60),
            );
            let reset =
                chrono::DateTime::from_timestamp(now.timestamp().checked_add(seconds(w))?, 0)?;
            out.insert(format!("codex_{name}_reset_at"), json!(reset));
        }
        out.insert("codex_usage_updated_at".into(), json!(now));
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_windows_never_fill_missing_spark_and_primary_can_be_the_week() {
        let now = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let mut raw = json!({"email":null,"rate_limit":{"primary_window":{"used_percent":100}},"additional_rate_limits":null});
        let usage: Usage = serde_json::from_value(raw.clone()).unwrap();
        assert!(usage.windows(true, now).is_none());
        assert_eq!(
            usage.windows(false, now).unwrap()["codex_primary_used_percent"],
            100.0
        );
        raw["additional_rate_limits"] = json!([{"metered_feature":"unrelated","rate_limit":{"primary_window":{}}},
          {"metered_feature":"codex_bengalfox","rate_limit":{"primary_window":{"used_percent":43,"limit_window_seconds":604800,"reset_after_seconds":70},
             "secondary_window":{"used_percent":12,"limit_window_seconds":18000,"reset_after_seconds":2}}}]);
        let usage: Usage = serde_json::from_value(raw).unwrap();
        let windows = usage.windows(true, now).unwrap();
        assert_eq!(windows["codex_5h_used_percent"], 12.0);
        assert_eq!(windows["codex_7d_used_percent"], 43.0);
        assert_eq!(
            windows["codex_7d_reset_at"],
            json!(now + chrono::Duration::seconds(70))
        );
    }

    #[test]
    fn absolute_reset_without_relative_time_is_not_already_expired() {
        let now = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let usage: Usage = serde_json::from_value(json!({"rate_limit":{"primary_window":{
            "used_percent":95,"limit_window_seconds":18000,"reset_at":now.timestamp()+90
        }}}))
        .unwrap();
        let windows = usage.windows(false, now).unwrap();
        assert_eq!(
            windows["codex_5h_reset_at"],
            json!(now + chrono::Duration::seconds(90))
        );
        assert_eq!(windows["codex_primary_reset_after_seconds"], 90);
    }

    #[test]
    fn legacy_card_projects_decimal_balance_and_only_expiration_details() {
        let extra = json!({(CREDITS):{"fetched_at":1,"credits":{"has_credits":true,"balance":"0.00000100","internal":"private"}},
            (RESET):{"available_count":1,"credits":[{"id":"private","expires_at":"2030-01-01T00:00:00Z"}]}});
        let mut out = Object::new();
        project(extra.as_object().unwrap(), &mut out);
        assert_eq!(out[CREDITS]["credits"]["balance"], "0.00000100");
        assert_eq!(
            out[RESET]["credits"][0],
            json!({"expires_at":"2030-01-01T00:00:00Z"})
        );
        assert!(out[CREDITS]["credits"].get("internal").is_none());
    }
    #[test]
    fn credit_details_project_expirations_and_preserve_partial_counts() {
        let mut usage = Usage::default();
        usage.merge_details(&json!({"availableCount":" 2 ","items":[
            {"status":"available","expiresAt":"2030-01-01","id":"internal"},
            {"status":"redeemed","expires_at":"unused"}]}));
        assert_eq!(
            usage.reset_snapshot(),
            Some(json!({"available_count":2,"credits":[{"expires_at":"2030-01-01"}]}))
        );
        usage.merge_details(&json!([{"reset_type":"codex_rate_limits","status":"available"}]));
        assert_eq!(usage.reset_snapshot(), None);
        usage.merge_details(&json!([]));
        assert_eq!(usage.reset_snapshot(), Some(json!({"available_count":0})));
    }
}

#[test]
fn earliest_credit_requires_complete_details_and_stays_private() {
    let mut usage = Usage::default();
    let mut details = json!({"available_count":2,"credits":[
        {"creditId":"later","expiresAt":"2031-01-01T00:00:00Z"},
        {"credit_id":"first","expires_at":"2030-12-31T23:00:00Z"},
        {"status":"redeemed"},{"reset_type":"other"}]});
    usage.merge_details(&details);
    assert_eq!(usage.selected_credit.as_deref(), Some("first"));
    assert!(!json!(usage).to_string().contains("first"));
    details["available_count"] = json!(3);
    usage.merge_details(&details);
    assert!(usage.selected_credit.is_none());
    details["available_count"] = json!(2);
    for invalid in [
        json!({"id":"x"}),
        json!({"id":"x","expiresAt":"bad"}),
        json!({"expiresAt":"2029-01-01T00:00:00Z"}),
    ] {
        details["credits"][0] = invalid;
        usage.merge_details(&details);
        assert!(usage.selected_credit.is_none());
    }
}
