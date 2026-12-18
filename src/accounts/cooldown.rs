//! Observations from direct Anthropic API-key calls, not wallet or retry state.
use super::{Result, dispatch::Route};
use crate::Store;
use axum::http::HeaderMap;

#[derive(Default)]
struct Limits {
    global: Option<i64>,
    fable: Option<i64>,
    official: bool,
    session_end: Option<i64>,
}

fn window_reset(
    short: Option<i64>,
    long: Option<i64>,
    short_exceeded: bool,
    long_exceeded: bool,
) -> Option<i64> {
    match (short_exceeded, long_exceeded) {
        (true, true) => long.or(short),
        (true, false) => short,
        (false, true) => long,
        (false, false) => short.into_iter().chain(long).min(),
    }
}
pub(super) fn retry_after_seconds(raw: &str, now: i64) -> Option<i64> {
    raw.parse().ok().or_else(|| {
        let time = httpdate::parse_http_date(raw)
            .ok()?
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .ok()?;
        Some(
            i64::try_from(time.as_secs())
                .ok()?
                .saturating_sub(now)
                .max(0),
        )
    })
}

pub(super) fn openai_compatible_reset(headers: &HeaderMap) -> (Option<i64>, Option<i64>) {
    let get = |key: &str| headers.get(key)?.to_str().ok();
    let reset = |name: &str| {
        get(name)?
            .parse::<i64>()
            .ok()
            .filter(|v| chrono::DateTime::from_timestamp(*v, 0).is_some())
    };
    let exceeded = |w: &str| {
        get(&format!(
            "anthropic-ratelimit-unified-{w}-surpassed-threshold"
        ))
        .is_some_and(|s| s.eq_ignore_ascii_case("true"))
            || get(&format!("anthropic-ratelimit-unified-{w}-utilization"))
                .and_then(|s| s.parse::<f64>().ok())
                .is_some_and(|u| u >= 1. - 1e-9)
    };
    let short = reset("anthropic-ratelimit-unified-5h-reset");
    let long = reset("anthropic-ratelimit-unified-7d-reset");
    if let Some(t) = window_reset(short, long, exceeded("5h"), exceeded("7d")) {
        return (Some(t), short.or(Some(t)));
    }
    let aggregate = reset("anthropic-ratelimit-unified-reset");
    (aggregate, aggregate)
}
fn classify(headers: &HeaderMap, now: i64) -> Limits {
    let get = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    let reset = |w: &str| {
        get(&format!("anthropic-ratelimit-unified-{w}-reset"))
            .parse::<i64>()
            .ok()
    };
    let exceeded = |w: &str| {
        get(&format!(
            "anthropic-ratelimit-unified-{w}-surpassed-threshold"
        ))
        .eq_ignore_ascii_case("true")
            || get(&format!("anthropic-ratelimit-unified-{w}-utilization"))
                .parse::<f64>()
                .is_ok_and(|u| u >= 1. - 1e-9)
    };
    let rejected = |w: &str| {
        get(&format!("anthropic-ratelimit-unified-{w}-status"))
            .trim()
            .eq_ignore_ascii_case("rejected")
    };
    let bounded = |ts: Option<i64>, horizon| {
        ts.map(|v| if v > 100_000_000_000 { v / 1000 } else { v })
            .filter(|v| *v > now && *v <= now + horizon)
    };
    let (short, long, unified) = (
        reset("5h"),
        reset("7d"),
        get("anthropic-ratelimit-unified-reset").parse().ok(),
    );
    let fable = (rejected("7d_oi") || exceeded("7d_oi"))
        .then(|| bounded(reset("7d_oi"), 8 * 86400).or_else(|| bounded(unified, 8 * 86400)))
        .flatten();
    // Exhausted official windows take precedence; a model-only limit must not close the whole account.
    if let Some(ts) = exceeded("7d")
        .then(|| bounded(long, 8 * 86400))
        .flatten()
        .or_else(|| {
            (exceeded("5h") || rejected("5h"))
                .then(|| bounded(short, 6 * 3600))
                .flatten()
        })
    {
        return Limits {
            global: Some(ts),
            fable,
            official: true,
            session_end: None,
        };
    }
    if fable.is_some() {
        return Limits {
            fable,
            official: true,
            ..Default::default()
        };
    }
    let window = window_reset(short, long, exceeded("5h"), exceeded("7d"));
    Limits {
        global: Some(window.or(unified).unwrap_or(now + 5)),
        session_end: window.and(short).or(window).or(unified),
        ..Default::default()
    }
}

pub(crate) fn needs_body(route: &Route, status: u16, headers: &HeaderMap) -> bool {
    if !route.handles_error(status) {
        return false;
    }
    if matches!(status, 400 | 404) {
        return true;
    }
    if !route
        .rules
        .iter()
        .any(|rule| rule.code == i64::from(status))
    {
        return false;
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    (route.pool.is_some() && !route.custom_codes_enabled())
        || status != 429
        || !classify(headers, now).official
}

pub(crate) async fn observe(
    store: &Store,
    route: &Route,
    status: u16,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<()> {
    if !route.handles_error(status) {
        return Ok(());
    }
    let observed = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let now = observed.timestamp();
    if route.pool.is_some() && !route.custom_codes_enabled() {
        super::temp_rules::apply(store, route, status, body, now).await?;
        return Ok(());
    }
    let mut limits = if status == 429 {
        classify(headers, now)
    } else {
        Limits::default()
    };
    if !limits.official && super::temp_rules::apply(store, route, status, body, now).await? {
        return Ok(());
    }
    let db = &store.0;
    let id = &route.account_id;
    if status == 529 {
        overload(store, id, &route.credential_tag, now).await?;
    } else if status == 429 {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        if route.is_bedrock() {
            let settings = crate::settings::cooldown::effective(&mut tx).await?;
            if settings.enabled {
                super::temp_rules::apply_on(
                    &mut tx,
                    store,
                    id,
                    &route.credential_tag,
                    super::temp_rules::Change::Model {
                        model: route.scheduling_model().into(),
                        until: now + settings.cooldown_seconds,
                        reason: "bedrock_throttling".into(),
                    },
                    now,
                )
                .await?;
            }
            tx.commit().await?;
            return Ok(());
        }
        if !limits.official && limits.session_end.is_none() {
            match crate::settings::cooldown::effective(&mut tx).await {
                Ok(settings) if settings.enabled => {
                    limits.global = Some(now + settings.cooldown_seconds)
                }
                Ok(_) => return Ok(()),
                Err(_) => eprintln!("Failed to read 429 cooldown settings; using default"),
            }
        }
        let changed = sqlx::query("UPDATE upstream_account_data SET
            rate_limited_at=CASE WHEN ?1 IS NULL THEN rate_limited_at ELSE ?2 END,
            rate_limit_reset_at=CASE WHEN ?1 IS NULL THEN rate_limit_reset_at ELSE max(coalesce(rate_limit_reset_at,?1),?1) END,
            fable_limit_until=CASE WHEN ?3 IS NOT NULL AND coalesce(fable_observed_us,0)<=?5 THEN max(coalesce(fable_limit_until,?3),?3) ELSE fable_limit_until END,
            fable_observed_us=CASE WHEN ?3 IS NOT NULL THEN max(coalesce(fable_observed_us,0),?5) ELSE fable_observed_us END
            WHERE account_id=?4 AND credential_tag=?6").bind(limits.global).bind(now).bind(limits.fable).bind(id).bind(observed.timestamp_micros()).bind(&route.credential_tag).execute(&mut *tx).await?;
        if changed.rows_affected() == 1
            && let Some(end) = limits
                .session_end
                .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
            && let Some(start) = end.checked_sub_signed(chrono::Duration::hours(5))
        {
            super::session_window::save(
                &mut tx,
                id,
                observed.timestamp_micros(),
                Some(start.timestamp_micros()),
                Some(end.timestamp_micros()),
                "rejected",
            )
            .await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

pub(crate) async fn overload(
    store: &Store,
    id: &str,
    credential_tag: &[u8],
    now: i64,
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let minutes = match crate::settings::cooldown::overload(&mut tx).await {
        Ok(cfg) if cfg.enabled => cfg.cooldown_minutes,
        Ok(_) => return Ok(()),
        Err(_) => store.8.overload_minutes(),
    };
    sqlx::query(
        "UPDATE upstream_account_data SET overload_until=? WHERE account_id=? AND credential_tag=?",
    )
    .bind(now.saturating_add(minutes.saturating_mul(60)))
    .bind(id)
    .bind(credential_tag)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn limits(headers: &HeaderMap, now: i64) -> (Option<i64>, Option<i64>, bool, Option<i64>) {
        let l = classify(headers, now);
        (l.global, l.fable, l.official, l.session_end)
    }
    #[test]
    fn official_window_precedence_and_model_only_recovery() {
        let now = 1_800_000_000;
        let mut h = HeaderMap::new();
        assert_eq!(limits(&h, now), (Some(now + 5), None, false, None));
        h.insert(
            "anthropic-ratelimit-unified-reset",
            "1799999999".parse().unwrap(),
        );
        assert_eq!(limits(&h, now), (Some(now - 1), None, false, Some(now - 1)));
        h.insert(
            "anthropic-ratelimit-unified-7d_oi-status",
            "rejected".parse().unwrap(),
        );
        h.insert(
            "anthropic-ratelimit-unified-7d_oi-reset",
            "1800000001000".parse().unwrap(),
        );
        assert_eq!(limits(&h, now), (None, Some(now + 1), true, None));
        h.insert(
            "anthropic-ratelimit-unified-5h-status",
            "rejected".parse().unwrap(),
        );
        h.insert(
            "anthropic-ratelimit-unified-5h-reset",
            "1800000002000".parse().unwrap(),
        );
        assert_eq!(limits(&h, now), (Some(now + 2), Some(now + 1), true, None));
        h.insert(
            "anthropic-ratelimit-unified-7d-utilization",
            "1".parse().unwrap(),
        );
        h.insert(
            "anthropic-ratelimit-unified-7d-reset",
            "1800000100".parse().unwrap(),
        );
        assert_eq!(
            limits(&h, now),
            (Some(now + 100), Some(now + 1), true, None)
        );
    }

    #[test]
    fn ambiguous_windows_keep_the_five_hour_boundary() {
        let now = 1_800_000_000;
        let mut headers = HeaderMap::new();
        headers.insert(
            "anthropic-ratelimit-unified-5h-reset",
            "1800000900".parse().unwrap(),
        );
        headers.insert(
            "anthropic-ratelimit-unified-7d-reset",
            "1800000030".parse().unwrap(),
        );
        assert_eq!(
            limits(&headers, now),
            (Some(now + 30), None, false, Some(now + 900))
        );
    }
}
