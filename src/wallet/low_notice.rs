use super::Amount;
use crate::{
    decimal::Decimal,
    user_directory::{NoticePreferences, normalized},
};
use anyhow::Context;
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(super) mod delivery;
#[cfg(test)]
mod tests;

fn points(units: i128) -> String {
    let mut fraction = format!("{:08}", units % 100_000_000);
    while fraction.len() > 2 && fraction.ends_with('0') {
        fraction.pop();
    }
    format!("{}.{fraction}", units / 100_000_000)
}

fn crossing(raw: &str, percentage: bool, recharged: i128, old: i128, new: i128) -> Option<String> {
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    if raw.starts_with('-') {
        return None;
    }
    let mut threshold = Decimal::magnitude(&raw.parse().ok()?)?;
    if threshold.digits.is_empty() {
        return None;
    }
    if percentage && recharged > 0 {
        // Multiply the decimal coefficient one digit at a time. A wallet may
        // have 20 significant digits, so two full coefficients can exceed i128.
        let mut carry = 0;
        let mut digits = Vec::with_capacity(threshold.digits.len() + 20);
        for digit in threshold.digits.bytes().rev() {
            let product = i128::from(digit - b'0') * recharged + carry;
            digits.push(b'0' + (product % 10) as u8);
            carry = product / 10;
        }
        while carry > 0 {
            digits.push(b'0' + (carry % 10) as u8);
            carry /= 10
        }
        // Recharge is in 1e-8 units, and the configured rate is per hundred.
        threshold.point += digits.len() as i64 - threshold.digits.len() as i64 - 10;
        digits.reverse();
        while digits.last() == Some(&b'0') {
            digits.pop();
        }
        threshold.digits = String::from_utf8(digits).ok()?;
    }
    let rounded = threshold.units(8)?;
    let end = threshold.point + 8;
    let has_fraction = end < threshold.digits.len() as i64;
    let rounded_up = usize::try_from(end)
        .ok()
        .and_then(|i| threshold.digits.as_bytes().get(i))
        .is_some_and(|c| *c >= b'5');
    let ceiling = rounded.checked_add(i128::from(has_fraction && !rounded_up))?;
    (old >= ceiling && new < ceiling).then(|| points(rounded))
}

#[derive(sqlx::FromRow)]
struct Settings {
    threshold_value: Option<String>,
    threshold_type: String,
    balance_low_notify_threshold: String,
    balance_low_notify_recharge_url: String,
}

pub(super) async fn enqueue(
    db: &mut SqliteConnection,
    owner: &str,
    available: i128,
    cost: Amount,
    recharged: Amount,
    now_us: i64,
) -> anyhow::Result<()> {
    let Some(config)=sqlx::query_as::<_,Settings>("SELECT d.threshold_value,d.threshold_type,p.balance_low_notify_threshold,p.balance_low_notify_recharge_url
        FROM panel_settings p JOIN user_directory_profiles d ON d.user_id=? WHERE p.singleton=1 AND p.balance_low_notify_enabled AND d.notify_enabled")
        .bind(owner).fetch_optional(&mut *db).await? else{return Ok(())};
    let raw = config
        .threshold_value
        .as_deref()
        .unwrap_or(&config.balance_low_notify_threshold);
    let Some(threshold) = crossing(
        raw,
        config.threshold_type == "percentage",
        recharged.units(),
        available + cost.units(),
        available,
    ) else {
        return Ok(());
    };
    let prefs = NoticePreferences::for_owner(db, owner)
        .await
        .map_err(|_| anyhow::anyhow!("cannot read balance notification settings"))?
        .context("missing balance notification settings")?;
    let day = chrono::DateTime::from_timestamp_micros(now_us)
        .context("invalid balance notification time")?
        .date_naive()
        .to_string();
    let balance = points(available);
    let mut seen = HashSet::new();
    for item in prefs
        .emails()
        .map_err(|_| anyhow::anyhow!("invalid balance notification recipients"))?
    {
        if item["verified"] != true || item["disabled"] != false {
            continue;
        }
        let recipient = item["email"].as_str().unwrap_or("").trim();
        let key = normalized(recipient);
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        sqlx::query("INSERT INTO balance_low_alerts(user_id,reminder_day,recipient,recipient_key,balance,threshold,recharge_url) VALUES(?,?,?,?,?,?,?)
            ON CONFLICT(user_id,reminder_day,recipient_key) DO NOTHING")
            .bind(owner).bind(&day).bind(recipient).bind(key).bind(&balance).bind(&threshold).bind(&config.balance_low_notify_recharge_url).execute(&mut *db).await?;
    }
    Ok(())
}
