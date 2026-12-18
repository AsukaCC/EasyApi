//! Temporary scheduling rules on direct Anthropic API-key accounts.
use super::{Error, Result, crypto, dispatch::Route, record_change, weekly};
use crate::Store;
use chrono::{DateTime, SecondsFormat};
use serde_json::{Map, Value, json};

pub(crate) struct Rule {
    pub(super) code: i64,
    minutes: i64,
    keywords: Vec<String>,
    scope: String,
}

pub(super) fn editor_field(key: &str, value: &Value) -> Option<bool> {
    Some(match key {
        "temp_unschedulable_enabled" => value.is_boolean(),
        "temp_unschedulable_rules" => value.as_array().is_some_and(|rules| {
            rules.iter().all(|rule| {
                rule.as_object().is_some_and(|fields| {
                    fields.iter().all(|(name, val)| match name.as_str() {
                        "error_code" | "duration_minutes" => val.is_number() || val.is_string(),
                        "keywords" => val
                            .as_array()
                            .is_some_and(|values| values.iter().all(Value::is_string)),
                        "description" | "scope" => val.is_string(),
                        _ => false,
                    })
                })
            })
        }),
        _ => return None,
    })
}

pub(super) fn read(credentials: &Map<String, Value>) -> Vec<Rule> {
    if credentials.get("temp_unschedulable_enabled") != Some(&Value::Bool(true)) {
        return Vec::new();
    }
    credentials
        .get("temp_unschedulable_rules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let integer = |v: &Value| {
                v.as_i64()
                    .or_else(|| v.as_str()?.trim().parse().ok())
                    .or_else(|| v.as_f64().map(|n| n as i64))
            };
            let code = integer(&row["error_code"])?;
            let minutes = integer(&row["duration_minutes"])?;
            let keywords: Vec<_> = row["keywords"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            (code > 0 && minutes > 0 && !keywords.is_empty()).then(|| Rule {
                code,
                minutes,
                keywords,
                scope: row["scope"]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase(),
            })
        })
        .collect()
}

pub(super) fn model_blocked(extra: Option<&Map<String, Value>>, model: &str, now: i64) -> bool {
    exact_model_blocked(extra, model, now)
        || (model.to_ascii_lowercase().contains("fable")
            && exact_model_blocked(extra, "claude-fable-5", now))
}

pub(super) fn exact_model_blocked(
    extra: Option<&Map<String, Value>>,
    model: &str,
    now: i64,
) -> bool {
    model_reset_us(extra, model).is_some_and(|until| until > now)
}

pub(super) fn model_reset_us(extra: Option<&Map<String, Value>>, model: &str) -> Option<i64> {
    extra?.get("model_rate_limits")?[model]["rate_limit_reset_at"]
        .as_str()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.timestamp_micros())
}

pub(super) enum Change {
    ClearExpiredCredits(Value),
    ProviderModelLimits {
        model: String,
        family: Option<&'static str>,
        until: i64,
    },
    ProviderBalanceLow {
        platform: &'static str,
        until: i64,
    },
    Account {
        until: i64,
        reason: String,
    },
    Model {
        model: String,
        until: i64,
        reason: String,
    },
    AuthError(String),
}

pub(crate) fn sanitize_provider_message(text: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    static QUERY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)([?&](?:key|client_secret|access_token|refresh_token)=)[^&"\s]+"#)
            .unwrap()
    });
    static USERINFO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)([a-z][a-z0-9+.-]*://)[^/@\s"']+@"#).unwrap());
    static BEARER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{8,}").unwrap());
    let redacted = QUERY.replace_all(text, "${1}***");
    let redacted = USERINFO.replace_all(&redacted, "${1}***@");
    BEARER.replace_all(&redacted, "Bearer ***").into_owned()
}

// Classify only the provider message fields used by the original service.
// Keep the resulting diagnostic independent of the provider's raw text.
fn permanent_bad_request(raw: &[u8]) -> Option<&'static str> {
    fn message(value: &Value) -> Option<String> {
        match value {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Value::Object(_) | Value::Array(_) | Value::Number(_) | Value::Bool(_) => {
                Some(value.to_string())
            }
            _ => None,
        }
    }
    let body: Value = serde_json::from_slice(raw).ok()?;
    let text = if let Some(outer) = message(&body["error"]["message"]) {
        serde_json::from_str::<Value>(&outer)
            .ok()
            .and_then(|nested| message(&nested["error"]["message"]))
            .unwrap_or(outer)
    } else {
        message(&body["detail"]).or_else(|| message(&body["message"]))?
    };

    let redacted = sanitize_provider_message(&text);
    let prefix =
        String::from_utf8_lossy(&redacted.as_bytes()[..redacted.len().min(512)]).to_lowercase();
    [
        (
            "organization has been disabled",
            "Organization disabled (400)",
        ),
        ("credit balance", "Credit balance exhausted (400)"),
        (
            "identity verification is required",
            "Identity verification required (400)",
        ),
    ]
    .into_iter()
    .find(|(phrase, _)| prefix.contains(phrase))
    .map(|(_, summary)| summary)
}

pub(super) fn matched(
    rules: &[Rule],
    model: &str,
    status: u16,
    lower: &str,
    now: i64,
    explicit_model_only: bool,
    secret: impl Fn(&str) -> bool,
) -> Result<Option<Change>> {
    let found = rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.code == i64::from(status))
        .find_map(|(i, r)| {
            r.keywords
                .iter()
                .find(|k| lower.contains(&k.to_lowercase()))
                .map(|k| (i, r, k))
        });
    if let Some((index, rule, keyword)) = found {
        if explicit_model_only && rule.scope != "model" {
            return Ok(None);
        }
        let by_model = !model.is_empty()
            && match rule.scope.as_str() {
                "model" => true,
                "account" => false,
                _ => status != 401,
            };
        if status != 401 || by_model {
            let until = rule
                .minutes
                .checked_mul(60)
                .and_then(|n| now.checked_add(n))
                .filter(|&n| DateTime::from_timestamp(n, 0).is_some())
                .ok_or(Error::Storage)?;
            let public_keyword = if secret(keyword) {
                "[redacted]"
            } else {
                keyword.as_str()
            };
            let mut reason = json!({"until_unix":until,"triggered_at_unix":now,"status_code":status,
                "matched_keyword":public_keyword,"rule_index":index,"error_message":format!("Upstream returned HTTP {status}"),
                "scope":if by_model{"model"}else{"account"}});
            if by_model {
                reason["model"] = model.to_owned().into();
                return Ok(Some(Change::Model {
                    model: model.to_owned(),
                    until,
                    reason: reason.to_string(),
                }));
            }
            return Ok(Some(Change::Account {
                until,
                reason: reason.to_string(),
            }));
        }
    }
    Ok(None)
}

fn decision(
    route: &Route,
    status: u16,
    raw: &[u8],
    now: i64,
    oauth_cooldown_minutes: i64,
) -> Result<Option<Change>> {
    if status < 400 {
        return Ok(None);
    }
    let lower = String::from_utf8_lossy(raw).to_lowercase();
    let pool = route.pool.is_some() && !route.custom_codes_enabled();
    if route.is_bedrock() && !pool && matches!(status, 400 | 404) {
        let body = serde_json::from_slice::<Value>(raw).ok();
        let message = body
            .as_ref()
            .and_then(|v| v.get("message").or_else(|| v.pointer("/error/message")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if status == 400 && message.strip_suffix('.').unwrap_or(&message) == "operation not allowed"
        {
            return Ok(Some(Change::AuthError(
                "Bedrock account blocked (400): operation not allowed".into(),
            )));
        }
        if status == 404 && message.starts_with("model use case details have not been submitted") {
            return Ok(Some(Change::AuthError(
                "Bedrock model use case not submitted (404)".into(),
            )));
        }
    }
    if status == 404 && !pool {
        let normalized = lower
            .replace(['_', '-'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if normalized.contains("model")
            && (normalized.contains("not found") || normalized.contains("unknown model"))
        {
            return Ok(Some(Change::Model {
                model: route.scheduling_model().into(),
                until: now + 1800,
                reason: "upstream_404_model_not_found".into(),
            }));
        }
    }
    if let Some(rule) = matched(
        &route.rules,
        route.scheduling_model(),
        status,
        &lower,
        now,
        false,
        |s| route.echoes_secret(s),
    )? {
        return Ok(Some(rule));
    }
    if pool {
        return Ok(None);
    }
    if status == 401
        && let Some(account) = &route.direct_oauth
    {
        return Ok(Some(account.unauthorized(now, oauth_cooldown_minutes)));
    }
    let message = match status {
        400 if route.is_bedrock() => return Ok(None),
        400 => return Ok(permanent_bad_request(raw).map(|m| Change::AuthError(m.into()))),
        401 => "Authentication failed (401): invalid or expired credentials",
        402 => "Payment required (402): insufficient balance or billing issue",
        403 => "Access forbidden (403): account may be suspended or lack permissions",
        429 | 529 => return Ok(None),
        _ if route.custom_codes_enabled() => {
            return Ok(Some(Change::AuthError(format!(
                "Custom error code {status}: Custom error code triggered"
            ))));
        }
        _ => return Ok(None),
    };
    Ok(Some(Change::AuthError(message.into())))
}

pub(super) async fn apply(
    store: &Store,
    route: &Route,
    status: u16,
    raw: &[u8],
    now: i64,
) -> Result<bool> {
    let Some(change) = decision(route, status, raw, now, store.8.oauth_401_minutes())? else {
        return Ok(false);
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    apply_on(
        &mut tx,
        store,
        &route.account_id,
        &route.credential_tag,
        change,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub(super) async fn apply_on(
    db: &mut sqlx::SqliteConnection,
    store: &Store,
    id: &str,
    credential_tag: &[u8],
    change: Change,
    now: i64,
) -> Result<()> {
    // Re-read under the write lock. Stale responses cannot alter a rotated or archived account.
    let row:Option<(Vec<u8>,Option<i64>)>=sqlx::query_as(
        "SELECT d.envelope,d.temp_unschedulable_until FROM upstream_account_data d
         JOIN managed_upstream_accounts a ON a.id=d.account_id WHERE d.account_id=? AND d.credential_tag=? AND a.deleted_at IS NULL")
        .bind(id).bind(credential_tag).fetch_optional(&mut *db).await?;
    let Some((sealed, previous)) = row else {
        return Ok(());
    };
    let mut fields = crypto::open(&store.1, id, &sealed)?;
    let mut deadline = None;
    let mut auth_failed = false;
    match change {
        Change::ProviderBalanceLow { platform, until } => {
            fields
                .extra
                .get_or_insert_with(Map::new)
                .insert(format!("{platform}_balance_low"), true.into());
            if previous.is_none_or(|t| t < until) {
                fields.temp_unschedulable_reason = "cn_balance_low: 余额不足，账号临时停调".into();
                deadline = Some(until);
            }
        }
        Change::Account { until, reason } => {
            if previous.is_some_and(|t| t >= until) {
                return Ok(());
            }
            fields.temp_unschedulable_reason = reason;
            deadline = Some(until);
        }
        Change::Model {
            model,
            until,
            reason,
        } => {
            let stamp = |t| {
                DateTime::from_timestamp(t, 0)
                    .map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true))
                    .ok_or(Error::Storage)
            };
            let extra = fields.extra.get_or_insert_with(Map::new);
            let limits = extra.entry("model_rate_limits").or_insert(Value::Null);
            if limits.is_null() {
                *limits = json!({});
            }
            limits.as_object_mut().ok_or(Error::Storage)?.insert(
                model,
                json!({
                "rate_limited_at":stamp(now)?,"rate_limit_reset_at":stamp(until)?,"reason":reason}),
            );
        }
        Change::ClearExpiredCredits(expected) => {
            let Some(limits) = fields
                .extra
                .as_mut()
                .and_then(|v| v.get_mut("model_rate_limits"))
                .and_then(Value::as_object_mut)
            else {
                return Ok(());
            };
            if limits.get(super::overages::SCOPE) != Some(&expected) {
                return Ok(());
            }
            limits.remove(super::overages::SCOPE);
        }
        Change::ProviderModelLimits {
            model,
            family,
            until,
        } => {
            if model == super::overages::SCOPE
                && fields
                    .extra
                    .as_ref()
                    .and_then(|e| e.get(super::overages::ENABLED))
                    .and_then(Value::as_bool)
                    != Some(true)
            {
                return Ok(());
            }
            let time = |t| {
                DateTime::from_timestamp(t, 0)
                    .map(|v| v.to_rfc3339_opts(SecondsFormat::Secs, true))
                    .ok_or(Error::Storage)
            };
            let entry = json!({"rate_limited_at":time(now)?,"rate_limit_reset_at":time(until)?});
            let extra = fields.extra.get_or_insert_with(Map::new);
            let limits = extra.entry("model_rate_limits").or_insert(Value::Null);
            if limits.is_null() {
                *limits = json!({});
            }
            let limits = limits.as_object_mut().ok_or(Error::Storage)?;
            let mut changed = false;
            for scope in std::iter::once(model.as_str()).chain(family) {
                let previous = limits.get(scope);
                let reset = previous
                    .and_then(|v| v["rate_limit_reset_at"].as_str())
                    .and_then(|t| DateTime::parse_from_rfc3339(t).ok());
                let explicit_rule = previous
                    .and_then(|v| v["reason"].as_str())
                    .is_some_and(|s| !s.is_empty());
                if reset.is_some_and(|t| {
                    t.timestamp() >= until || (explicit_rule && t.timestamp() > now)
                }) {
                    continue;
                }
                limits.insert(scope.into(), entry.clone());
                changed = true;
            }
            if !changed {
                return Ok(());
            }
        }
        Change::AuthError(message) => {
            auth_failed = true;
            fields.error_message = message;
        }
    }
    let updated:String=sqlx::query_scalar(
        "UPDATE upstream_account_data SET envelope=?1,temp_unschedulable_until=coalesce(?2,temp_unschedulable_until),
         status=CASE WHEN ?3 THEN 'error' ELSE status END,
         schedulable=CASE WHEN ?3 THEN 0 ELSE schedulable END,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?4 RETURNING updated_at")
        .bind(crypto::seal(&store.1,id,&fields)?).bind(deadline).bind(auth_failed).bind(id).fetch_one(&mut *db).await?;
    weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
    record_change(db, id).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanent_400_uses_the_redacted_message_prefix() {
        let message = format!(
            "https://fixture.invalid/?key={} credit balance",
            "x".repeat(700)
        );
        assert_eq!(
            permanent_bad_request(
                &serde_json::to_vec(&json!({"error":{"message":message}})).unwrap()
            ),
            Some("Credit balance exhausted (400)")
        );
        let late = format!("{} credit balance", "x".repeat(512));
        assert_eq!(
            permanent_bad_request(&serde_json::to_vec(&json!({"detail":late})).unwrap()),
            None
        );
        assert_eq!(
            permanent_bad_request(
                br#"{"error":{"message":"bad argument"},"detail":"credit balance"}"#
            ),
            None
        );
    }
}
