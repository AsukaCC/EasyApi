//! Observations from billed xAI text traffic, bound to the route which sent the request.
use super::{Report, SNAPSHOT, billing, stamp};
use crate::{
    Store,
    accounts::{Result, crypto, dto::Object, openai_ws::Account, record_change},
};
use axum::http::HeaderMap;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{Value, json};
use std::time::SystemTime;

pub(in crate::accounts) const SCHEDULER_FIELDS: &[&str] = &[
    "grok_sched_utilization",
    "grok_sched_usage_updated_at",
    "grok_sched_reset_at",
];

pub(in crate::accounts) fn observed_at(extra: &Object) -> Option<DateTime<Utc>> {
    extra
        .get(SNAPSHOT)?
        .get("updated_at")?
        .as_str()?
        .parse()
        .ok()
}

fn utilization(snapshot: &Object) -> Option<(f64, Option<i64>)> {
    let mut best = None;
    for window in ["requests", "tokens"]
        .into_iter()
        .filter_map(|k| snapshot.get(k))
    {
        let (Some(limit), Some(remaining)) = (
            window["limit"].as_i64().filter(|n| *n > 0),
            window["remaining"].as_i64(),
        ) else {
            continue;
        };
        let used = (1.0 - remaining.clamp(0, limit) as f64 / limit as f64) * 100.0;
        if best.is_none_or(|(previous, _)| used > previous) {
            best = Some((used, window["reset_unix"].as_i64()));
        }
    }
    best
}

fn project(extra: &mut Object, snapshot: &Object, now: DateTime<Utc>) {
    let Some((used, reset)) = utilization(snapshot) else {
        return;
    };
    extra.insert("grok_sched_utilization".into(), json!(used));
    extra.insert(
        "grok_sched_usage_updated_at".into(),
        json!(now.to_rfc3339_opts(SecondsFormat::Secs, true)),
    );
    if let Some(reset) = reset.filter(|end| *end > now.timestamp()) {
        extra.insert(
            "grok_sched_reset_at".into(),
            json!(stamp(reset.min(now.timestamp() + 25 * 3600))),
        );
    }
}

fn due(last: Option<DateTime<Utc>>, now: DateTime<Utc>, critical: bool) -> bool {
    last.is_none_or(|last| now >= last && (critical || now - last >= Duration::seconds(30)))
}

pub(crate) async fn observe(
    store: &Store,
    account: &Account,
    headers: &HeaderMap,
    status: u16,
    caller_key: &str,
) -> Result<()> {
    persist(
        store,
        account,
        headers,
        status,
        caller_key,
        SystemTime::now().into(),
        None,
    )
    .await
    .map(|_| ())
}

pub(super) async fn persist(
    store: &Store,
    account: &Account,
    headers: &HeaderMap,
    status: u16,
    caller_key: &str,
    now: DateTime<Utc>,
    rejection: Option<(&super::rejection::Class, &str)>,
) -> Result<bool> {
    let mut report = Report::read(headers, status, now.timestamp(), &account.model, &|s| {
        account.echoes_credential(s) || (!caller_key.is_empty() && s.contains(caller_key))
    });
    if let Some((class, _)) = rejection {
        class.apply_spending(&mut report);
    }
    let recovery = account.oauth.is_some()
        && account.grok_previous_rate.is_some()
        && (200..300).contains(&status);
    let critical = recovery
        || status == 429
        || report.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .get("retry_after_seconds")
                .and_then(Value::as_i64)
                .is_some_and(|s| s > 0)
                || ["requests", "tokens"].iter().any(|k| {
                    snapshot
                        .get(*k)
                        .and_then(|w| w["remaining"].as_i64())
                        .is_some_and(|n| n <= 0)
                })
        });
    if rejection.is_none()
        && !recovery
        && (report.snapshot.is_none() || !critical && !due(account.grok_observed_at, now, false))
    {
        return Ok(false);
    }
    // Keep critical deadlines monotonic even when two responses acquire the writer out of order.
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let proxy_id = account.proxy.as_ref().map(|p| p.id.as_str());
    let row = sqlx::query_as::<_, (Vec<u8>, Option<i64>, Option<i64>)>(
        "SELECT d.envelope,d.rate_limited_at,d.rate_limit_reset_at FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.id=? AND a.platform='grok' AND a.account_type=? AND a.deleted_at IS NULL AND d.credential_tag=? AND a.proxy_id IS ?
         AND (a.proxy_id IS NULL OR EXISTS(SELECT 1 FROM current_upstream_proxies p WHERE p.id=a.proxy_id))"
    )
    .bind(&account.id)
    .bind(if account.oauth.is_some() { "oauth" } else { "apikey" })
    .bind(&account.credential_tag)
    .bind(proxy_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((envelope, start, reset)) = row else {
        return Ok(false);
    };
    if let Some(proxy) = &account.proxy
        && crate::proxies::migration_proxy_tag(&mut tx, &store.1, &proxy.id).await? != proxy.tag
    {
        return Ok(false);
    }
    let mut fields = crypto::open(&store.1, &account.id, &envelope)?;
    let previous = start.zip(reset);
    let changes = report.changes(account.oauth.is_some(), &fields, previous);
    let clear = changes.clear_rate && account.grok_previous_rate == previous;
    let deadline = changes.rate.filter(|_| account.pool.is_none());
    let cooldown = match rejection {
        Some((class, low)) => {
            class.cooldown(account, status, low, now.timestamp(), caller_key, deadline)?
        }
        None => None,
    };
    let extend = deadline.filter(|end| reset.is_none_or(|previous| *end > previous));
    if let Some(end) = extend {
        sqlx::query("UPDATE upstream_account_data SET rate_limited_at=?,rate_limit_reset_at=? WHERE account_id=?")
            .bind(now.timestamp()).bind(end).bind(&account.id).execute(&mut *tx).await?;
    }
    if clear {
        sqlx::query("UPDATE upstream_account_data SET rate_limited_at=NULL,rate_limit_reset_at=NULL WHERE account_id=?")
            .bind(&account.id).execute(&mut *tx).await?;
    }
    let extra = fields.extra.get_or_insert_with(Object::new);
    if due(observed_at(extra), now, critical)
        && let Some(mut snapshot) = changes.snapshot
    {
        snapshot.insert(
            "updated_at".into(),
            json!(now.to_rfc3339_opts(SecondsFormat::Micros, true)),
        );
        project(extra, &snapshot, now);
        extra.insert(SNAPSHOT.into(), snapshot.into());
        billing::save_fields(store, &mut tx, &account.id, &fields).await?;
    } else if extend.is_some() || clear {
        record_change(&mut tx, &account.id).await?;
    }
    let cooled = deadline.is_some() || cooldown.is_some();
    if let Some(change) = cooldown {
        use crate::accounts::temp_rules::{self, Change};
        let already_longer = matches!(&change, Change::Model { model, until, .. }
            if temp_rules::exact_model_blocked(fields.extra.as_ref(),model,until.saturating_mul(1_000_000)));
        if !already_longer {
            temp_rules::apply_on(
                &mut tx,
                store,
                &account.id,
                &account.credential_tag,
                change,
                now.timestamp(),
            )
            .await?;
        }
    }
    tx.commit().await?;
    if account.oauth.is_some() {
        let rejected =
            status == 429 || matches!(rejection, Some((super::rejection::Class::Free(_), _)));
        super::team::observe(
            store,
            &fields.credentials,
            &account.model,
            now.timestamp(),
            deadline.map(|end| reset.map_or(end, |old| old.max(end))),
            rejected,
        );
    }
    Ok(cooled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_uses_tightest_window_and_bounds_its_reset() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let mut extra = Object::new();
        let snap = json!({"requests":{"limit":100,"remaining":40,"reset_unix":1800000100},
            "tokens":{"limit":1000,"remaining":50,"reset_unix":1800200000}});
        project(&mut extra, snap.as_object().unwrap(), now);
        assert_eq!(extra["grok_sched_utilization"], 95.0);
        assert_eq!(
            extra["grok_sched_reset_at"],
            stamp(now.timestamp() + 25 * 3600).unwrap()
        );
        let tie = json!({"requests":{"limit":10,"remaining":0,"reset_unix":1800000900},
            "tokens":{"limit":10,"remaining":-1,"reset_unix":1800000600}});
        project(&mut extra, tie.as_object().unwrap(), now);
        assert_eq!(
            extra["grok_sched_reset_at"],
            stamp(now.timestamp() + 900).unwrap()
        );
        assert!(!due(Some(now), now + Duration::seconds(1), false));
        assert!(due(Some(now), now + Duration::seconds(1), true));
        assert!(!due(Some(now), now - Duration::seconds(1), true));
    }
}
