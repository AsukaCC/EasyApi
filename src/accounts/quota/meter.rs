use super::{CONFIG, Extra, RESET, USAGE, start, window, zone_name};
use crate::{
    Store,
    accounts::{crypto, record_change},
    groups::key_limit_units,
    wallet::Amount,
};
use anyhow::{Context, ensure};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(in crate::accounts) fn known_field(key: &str) -> bool {
    CONFIG.contains(&key) || USAGE.contains(&key) || RESET.contains(&key)
}

pub(super) fn units(extra: &Extra, key: &str) -> Option<i128> {
    match extra.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(Value::Number(n)) => key_limit_units(n.as_str()),
        Some(Value::String(s)) if key.ends_with("_limit") && s.trim().is_empty() => Some(0),
        Some(Value::String(s)) => key_limit_units(s.trim()),
        _ => None,
    }
}

// None skips the candidate. Some(true) also records the admission-time decision to meter it.
pub(in crate::accounts) fn eligibility(extra: Option<&Extra>, now: DateTime<Utc>) -> Option<bool> {
    let Some(extra) = extra else {
        return Some(false);
    };
    let total = units(extra, "quota_limit")?;
    if total > 0 && units(extra, "quota_used")? >= total {
        return None;
    }
    let mut limited = total > 0;
    for dim in ["daily", "weekly"] {
        let limit = units(extra, &format!("quota_{dim}_limit"))?;
        if limit == 0 {
            continue;
        }
        limited = true;
        let w = window(
            extra,
            dim,
            zone_name(extra).parse().unwrap_or(chrono_tz::UTC),
            now,
        );
        let current = start(extra, dim).is_some_and(|at| {
            if w.fixed {
                at >= w.start
            } else {
                at > now - Duration::days(if dim == "daily" { 1 } else { 7 })
            }
        });
        if current && units(extra, &format!("quota_{dim}_used"))? >= limit {
            return None;
        }
    }
    Some(limited)
}

fn add(
    extra: &mut Extra,
    key: &str,
    delta: i128,
    limit: i128,
    reset: bool,
) -> anyhow::Result<bool> {
    let old = if reset {
        0
    } else {
        units(extra, key).context("invalid stored account usage")?
    };
    let new = old
        .checked_add(delta)
        .and_then(Amount::from_units)
        .context("account quota overflow")?;
    extra.insert(key.into(), new.number().into());
    Ok(old < limit && old + delta >= limit)
}

pub(crate) async fn charge(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    delta: Amount,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let delta = delta.units();
    ensure!(delta >= 0, "invalid account quota cost");
    if delta == 0 {
        return Ok(());
    }
    let envelope:Vec<u8>=sqlx::query_scalar("SELECT d.envelope FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id WHERE d.account_id=? AND a.deleted_at IS NULL")
        .bind(id).fetch_one(&mut *db).await?;
    let mut fields = crypto::open(&store.1, id, &envelope)
        .map_err(|_| anyhow::anyhow!("unreadable quota account"))?;
    let extra = fields.extra.get_or_insert_with(Extra::new);
    let total = units(extra, "quota_limit").context("invalid account quota")?;
    let mut crossed = add(extra, "quota_used", delta, total, false)?;
    let tz = zone_name(extra).parse().unwrap_or(chrono_tz::UTC);
    for dim in ["daily", "weekly"] {
        let limit =
            units(extra, &format!("quota_{dim}_limit")).context("invalid account window limit")?;
        if limit == 0 {
            continue;
        }
        let w = window(extra, dim, tz, now);
        let reset_key = format!("quota_{dim}_reset_at");
        let expired = if w.fixed {
            extra
                .get(&reset_key)
                .and_then(Value::as_str)
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .is_none_or(|t| now >= t)
        } else {
            start(extra, dim)
                .is_none_or(|t| t <= now - Duration::days(if dim == "daily" { 1 } else { 7 }))
        };
        if expired || start(extra, dim).is_none() {
            extra.insert(
                format!("quota_{dim}_start"),
                now.to_rfc3339_opts(SecondsFormat::Micros, true).into(),
            );
        }
        if expired && w.fixed {
            extra.insert(
                reset_key,
                w.next.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
            );
        }
        crossed |= add(extra, &format!("quota_{dim}_used"), delta, limit, expired)?;
    }
    super::alerts::enqueue(db, id, extra, delta, now).await?;
    let sealed = crypto::seal(&store.1, id, &fields)
        .map_err(|_| anyhow::anyhow!("cannot seal quota account"))?;
    sqlx::query("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?").bind(sealed).bind(id).execute(&mut *db).await?;
    if crossed {
        record_change(db, id)
            .await
            .map_err(|_| anyhow::anyhow!("cannot record account quota change"))?;
    }
    Ok(())
}
