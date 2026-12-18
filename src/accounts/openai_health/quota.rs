use super::{Account, Rejection, Result, Store};
use crate::accounts::{crypto, dto::Object, record_change, tiers, weekly};
use axum::http::HeaderMap;
use chrono::{DateTime, SecondsFormat};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

struct Window {
    percent: Option<f64>,
    reset: Option<i64>,
    minutes: Option<i64>,
}
impl Window {
    fn read(headers: &HeaderMap, name: &str) -> Self {
        let get = |field: &str| {
            headers
                .get(format!("x-codex-{name}-{field}"))?
                .to_str()
                .ok()
        };
        Self {
            percent: get("used-percent")
                .and_then(|s| s.parse().ok())
                .filter(|v: &f64| v.is_finite()),
            reset: get("reset-after-seconds").and_then(|s| s.parse().ok()),
            minutes: get("window-minutes").and_then(|s| s.parse().ok()),
        }
    }
    fn write(&self, extra: &mut Map<String, Value>, name: &str) {
        for (suffix, value) in [
            ("used_percent", json!(self.percent)),
            ("reset_after_seconds", json!(self.reset)),
            ("window_minutes", json!(self.minutes)),
        ] {
            if !value.is_null() {
                extra.insert(format!("codex_{name}_{suffix}"), value);
            }
        }
    }
    fn exhausted(&self, now: i64) -> Option<i64> {
        if self.percent? < 100. {
            return None;
        }
        valid(now.checked_add(self.reset?)?)
    }
}
fn valid(t: i64) -> Option<i64> {
    DateTime::from_timestamp(t, 0).map(|_| t)
}
fn stamp(t: i64) -> Option<String> {
    Some(DateTime::from_timestamp(t, 0)?.to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub(in crate::accounts) fn primary_is_short(primary: Option<i64>, secondary: Option<i64>) -> bool {
    match (primary, secondary) {
        (Some(p), Some(s)) => p < s,
        (Some(p), None) => p <= 360,
        (None, Some(s)) => s > 360,
        (None, None) => false,
    }
}

pub(in crate::accounts) fn codex(
    headers: &HeaderMap,
    now: i64,
) -> (Map<String, Value>, Option<i64>) {
    let primary = Window::read(headers, "primary");
    let secondary = Window::read(headers, "secondary");
    let primary_short = primary_is_short(primary.minutes, secondary.minutes);
    let (short, long) = if primary_short {
        (&primary, &secondary)
    } else {
        (&secondary, &primary)
    };
    let mut extra = Map::new();
    primary.write(&mut extra, "primary");
    secondary.write(&mut extra, "secondary");
    if let Some(p) = headers
        .get("x-codex-primary-over-secondary-limit-percent")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
    {
        extra.insert("codex_primary_over_secondary_percent".into(), json!(p));
    }
    if !extra.is_empty() {
        extra.insert("codex_usage_updated_at".into(), json!(stamp(now)));
        for (name, window) in [("5h", short), ("7d", long)] {
            window.write(&mut extra, name);
            if let Some(reset) = window
                .reset
                .and_then(|s| now.checked_add(s.max(0)))
                .and_then(stamp)
            {
                extra.insert(format!("codex_{name}_reset_at"), reset.into());
            }
        }
    }
    (extra, long.exhausted(now).or_else(|| short.exhausted(now)))
}

fn go_reset(message: &str, now: i64) -> Option<i64> {
    use regex::Regex;
    use std::sync::LazyLock;
    static PREFIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i-u)\bresets\s+in\s+").unwrap());
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i-u)^([0-9]+(?:\.[0-9]+)?)\s*(s|secs?|seconds?|m|mins?|minutes?|h|hrs?|hours?|d|days?|w|weeks?)\b"
    ).unwrap()
    });
    let mut remaining = &message[PREFIX.find(message)?.end()..];
    let mut nanos: i64 = 0;
    while let Some(part) = PART.captures(remaining.trim_start()) {
        let seconds: i64 = match part[2].as_bytes()[0].to_ascii_lowercase() {
            b's' => 1,
            b'm' => 60,
            b'h' => 3600,
            b'd' => 86400,
            b'w' => 604800,
            _ => return None,
        };
        let value = part[1].parse::<f64>().ok()? * (seconds * 1_000_000_000) as f64;
        if !(1.0..i64::MAX as f64).contains(&value) {
            return None;
        }
        nanos = nanos.checked_add(value as i64)?;
        remaining = &remaining.trim_start()[part.get(0)?.end()..];
    }
    (nanos > 0).then_some(())?;
    valid(now.checked_add(nanos / 1_000_000_000)?)
}

/// The upstream account-list column is varchar(100), measured in normalized characters.
pub(in crate::accounts) fn observed_plan(error: &Value) -> Option<&str> {
    if !matches!(
        error["type"].as_str(),
        Some("usage_limit_reached" | "rate_limit_exceeded")
    ) {
        return None;
    }
    error["plan_type"].as_str().map(str::trim).filter(|plan| {
        !plan.is_empty()
            && !plan.contains('\0')
            && crate::accounts::tiers::normalize(plan).chars().count() <= 100
    })
}

/// A fresh provider observation also repairs the index and credential tag of older rows.
pub(in crate::accounts) async fn save_plan(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    kind: &str,
    credentials: &mut Object,
    plan: &str,
) -> Result<Option<Vec<u8>>> {
    let lower = plan.to_lowercase();
    let tier = tiers::normalize(plan);
    // The normalized value is visible in the administrator's filter and stored outside the envelope.
    for key in [
        "api_key",
        "access_token",
        "refresh_token",
        "id_token",
        "proxy_key",
        "client_secret",
        "password",
    ] {
        if let Some(secret) = credentials
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let secret = secret.to_lowercase();
            if lower.contains(&secret) || tier.contains(&secret) {
                return Ok(None);
            }
        }
    }
    if !credentials
        .get("plan_type")
        .and_then(Value::as_str)
        .is_some_and(|current| current.trim().eq_ignore_ascii_case(plan))
    {
        credentials.insert("plan_type".into(), lower.into());
    }
    let tag = crypto::credential_tag(&store.1, "openai", kind, credentials)?;
    tiers::save(db, id, &tier).await?;
    Ok(Some(tag))
}

pub(in crate::accounts) fn body_reset(error: &Value, now: i64) -> Option<i64> {
    if !matches!(
        error["type"].as_str(),
        Some("usage_limit_reached" | "rate_limit_exceeded" | "GoUsageLimitError")
    ) {
        return None;
    }
    let number = |name: &str| {
        error[name]
            .as_i64()
            .or_else(|| error[name].as_str()?.parse().ok())
            .or_else(|| error[name].as_f64().map(|n| n as i64))
    };
    number("resets_at")
        .and_then(valid)
        .or_else(|| valid(now.checked_add(number("resets_in_seconds")?)?))
        .or_else(|| {
            (error["type"] == "GoUsageLimitError").then_some(())?;
            go_reset(error["message"].as_str()?, now)
        })
}

pub(super) async fn observe(
    db: &mut SqliteConnection,
    store: &Store,
    account: &Account,
    kind: &str,
    envelope: &[u8],
    rejection: &Rejection<'_>,
    now: i64,
) -> Result<()> {
    let (updates, codex_reset) = if account.platform == "openai" {
        codex(rejection.headers, now)
    } else {
        Default::default()
    };
    let error = &rejection.json["error"];
    let plan = (account.platform == "openai")
        .then(|| observed_plan(error))
        .flatten()
        .filter(|s| !account.echoes_credential(s));
    if !updates.is_empty() || plan.is_some() {
        let mut fields = crypto::open(&store.1, &account.id, envelope)?;
        let tag = if let Some(plan) = plan.filter(|s| {
            !super::super::probe_account::echoes_secret(
                &fields.credentials,
                None,
                account.proxy.as_ref(),
                &account.overrides,
                s,
            )
        }) {
            save_plan(db, store, &account.id, kind, &mut fields.credentials, plan).await?
        } else {
            None
        };
        if !updates.is_empty() {
            fields.extra.get_or_insert_with(Map::new).extend(updates);
        }
        let updated:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?,credential_tag=coalesce(?,credential_tag),updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=? RETURNING updated_at")
            .bind(crypto::seal(&store.1,&account.id,&fields)?).bind(tag).bind(&account.id).fetch_one(&mut *db).await?;
        weekly::save(db, &account.id, fields.extra.as_ref(), &updated).await?;
    }
    let (reset, end) = super::super::cooldown::openai_compatible_reset(rejection.headers);
    let provider_reset = if account.platform == "opencode_go"
        || crate::accounts::cn_protocol::is_cn_provider(account.platform)
    {
        let fields = crypto::open(&store.1, &account.id, envelope)?;
        super::cn::window_reset(account.platform, &fields, rejection.raw, now).or_else(|| {
            (account.platform == "opencode_go")
                .then(|| body_reset(error, now))
                .flatten()
        })
    } else {
        None
    };
    let (reset, end) = if let Some(t) = provider_reset.or(codex_reset) {
        (Some(t), None)
    } else if reset.is_some() {
        (reset, end)
    } else if rejection
        .headers
        .get("anthropic-ratelimit-unified-reset")
        .is_none_or(|v| v.is_empty())
    {
        (body_reset(error, now), None)
    } else {
        (None, None)
    };
    let reset = match reset {
        Some(t) => Some(t),
        None => {
            let cfg = crate::settings::cooldown::effective(&mut *db).await?;
            cfg.enabled.then_some(now + cfg.cooldown_seconds)
        }
    };
    let retry_at = if account.platform == "openai" {
        rejection
            .headers
            .get(axum::http::header::RETRY_AFTER)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| super::super::cooldown::retry_after_seconds(s.trim(), now))
            .filter(|seconds| *seconds > 0)
            .and_then(|seconds| now.checked_add(seconds))
            .and_then(valid)
    } else {
        None
    };
    if let Some(t) = reset.max(retry_at) {
        set_reset(db, &account.id, now, t).await?;
        if let Some(end) = end.and_then(|s| DateTime::from_timestamp(s, 0))
            && let Some(start) = end.checked_sub_signed(chrono::Duration::hours(5))
        {
            super::super::session_window::save(
                db,
                &account.id,
                now * 1_000_000,
                Some(start.timestamp_micros()),
                Some(end.timestamp_micros()),
                "rejected",
            )
            .await?;
        }
    }
    record_change(db, &account.id).await
}

pub(super) async fn set_reset(
    db: &mut SqliteConnection,
    id: &str,
    now: i64,
    reset: i64,
) -> Result<()> {
    sqlx::query("UPDATE upstream_account_data SET rate_limited_at=?,rate_limit_reset_at=? WHERE account_id=?")
            .bind(now).bind(reset).bind(id).execute(&mut *db).await?;
    Ok(())
}
