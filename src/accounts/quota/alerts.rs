use super::{Extra, meter::units};
use crate::{settings::NotifyEmail, wallet::Amount};
use anyhow::Context;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::HashSet;

fn crosses(limit: i128, threshold: i128, percentage: bool, old: i128, new: i128) -> bool {
    if threshold <= 0 || limit <= 0 {
        return false;
    }
    let point = if percentage {
        const HUNDRED: i128 = 100 * 100_000_000;
        if threshold >= HUNDRED {
            return false;
        }
        // Usage is an integer in 1e-8 points. Round the trigger upward so a
        // fractional unit cannot fire one unit early.
        (limit * (HUNDRED - threshold) + HUNDRED - 1) / HUNDRED
    } else {
        limit - threshold
    };
    point > 0 && old < point && new >= point
}

pub(super) async fn enqueue(
    db: &mut SqliteConnection,
    id: &str,
    extra: &Extra,
    delta: i128,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut alerts = Vec::new();
    for (dimension, prefix) in [
        ("daily", "quota_daily"),
        ("weekly", "quota_weekly"),
        ("total", "quota"),
    ] {
        let settings = format!("quota_notify_{dimension}");
        if extra
            .get(&format!("{settings}_enabled"))
            .and_then(Value::as_bool)
            != Some(true)
        {
            continue;
        }
        let limit = units(extra, &format!("{prefix}_limit")).unwrap_or(0);
        let used = units(extra, &format!("{prefix}_used")).unwrap_or(0);
        let threshold = units(extra, &format!("{settings}_threshold")).unwrap_or(0);
        let percentage = extra
            .get(&format!("{settings}_threshold_type"))
            .and_then(Value::as_str)
            == Some("percentage");
        if crosses(limit, threshold, percentage, used - delta, used) {
            let text = |n| {
                Amount::from_units(n)
                    .context("invalid quota alert amount")
                    .map(Amount::text)
            };
            alerts.push((
                dimension,
                text(used)?,
                text(limit)?,
                text(threshold)?,
                percentage,
            ));
        }
    }
    if alerts.is_empty() {
        return Ok(());
    }
    let config:Option<String>=sqlx::query_scalar("SELECT account_quota_notify_emails FROM panel_settings WHERE singleton=1 AND account_quota_notify_enabled=1").fetch_optional(&mut *db).await?;
    let Some(config) = config else { return Ok(()) };
    let (name, platform): (String, String) =
        sqlx::query_as("SELECT name,platform FROM managed_upstream_accounts WHERE id=?")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    let mut seen = HashSet::new();
    let day = now.date_naive().to_string();
    for entry in serde_json::from_str::<Vec<NotifyEmail>>(&config)? {
        let recipient = entry.email.trim();
        let key = recipient.to_lowercase();
        if entry.disabled || !entry.verified || key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        for (dimension, used, limit, threshold, percentage) in &alerts {
            sqlx::query("INSERT INTO account_quota_alerts(account_id,account_name,platform,dimension,reminder_day,recipient,recipient_key,used,quota_limit,threshold,percentage)
                VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(account_id,dimension,reminder_day,recipient_key) DO NOTHING")
                .bind(id).bind(&name).bind(&platform).bind(dimension).bind(&day).bind(recipient).bind(&key)
                .bind(used).bind(limit).bind(threshold).bind(percentage).execute(&mut *db).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_requires_a_positive_trigger_and_includes_its_upper_edge() {
        let scale = 100_000_000;
        assert!(crosses(
            100 * scale,
            20 * scale,
            false,
            79 * scale,
            80 * scale
        ));
        assert!(crosses(
            100 * scale,
            20 * scale,
            true,
            79 * scale,
            80 * scale
        ));
        assert!(!crosses(
            100 * scale,
            20 * scale,
            true,
            80 * scale,
            81 * scale
        ));
        assert!(!crosses(100 * scale, 100 * scale, false, 0, scale));
        assert!(!crosses(100 * scale, 101 * scale, true, 0, scale));
        assert!(!crosses(100 * scale, 0, false, 99 * scale, 100 * scale));
        // 50% of three smallest units lies between the first and second unit.
        assert!(crosses(3, 50 * scale, true, 1, 2));
        assert!(!crosses(3, 50 * scale, true, 0, 1));
    }
}
