use super::Store;
use crate::{
    settings::{self, mail_history::Candidate},
    wallet::Balances,
};
use anyhow::{Context, Result};
use chrono_tz::Tz;
use serde_json::Value;
use std::{collections::HashMap, time::Duration};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(super) enum Event {
    Recharge,
    Subscription(Tz),
}

impl Event {
    fn name(self) -> &'static str {
        match self {
            Self::Recharge => "balance.recharge_success",
            Self::Subscription(_) => "subscription.purchase_success",
        }
    }
}

pub(super) fn dispatch(store: &Store, doc: Value, event: Event) {
    let store = store.clone();
    tokio::spawn(async move {
        if !matches!(
            tokio::time::timeout(Duration::from_secs(30), send(&store, &doc, event)).await,
            Ok(Ok(()))
        ) {
            eprintln!("Payment fulfillment email delivery failed");
        }
    });
}

async fn send(store: &Store, doc: &Value, event: Event) -> Result<()> {
    let recipient = doc["user_email"].as_str().unwrap_or("").trim();
    if recipient.is_empty() {
        return Ok(());
    }
    let id = doc["id"].as_str().context("missing order identity")?;
    let keys = Candidate::payment(id, recipient, event.name());
    let sent: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM notification_email_history WHERE name IN (?,?))",
    )
    .bind(&keys.delivery)
    .bind(&keys.old_delivery)
    .fetch_one(&store.0)
    .await?;
    if sent {
        return Ok(());
    }
    let (subject, html) = message(store, doc, event, recipient).await?;
    settings::deliver_prepared(store, recipient.into(), subject, html)
        .await
        .map_err(anyhow::Error::msg)?;
    sqlx::query("INSERT INTO notification_email_history(name,value) VALUES(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(name) DO NOTHING")
        .bind(keys.delivery).execute(&store.0).await?;
    Ok(())
}

async fn message(
    store: &Store,
    doc: &Value,
    event: Event,
    recipient: &str,
) -> Result<(String, String)> {
    let user = doc["user_id"].as_str().context("missing order owner")?;
    let site: Option<String> =
        sqlx::query_scalar("SELECT site_name FROM panel_settings WHERE singleton=1")
            .fetch_optional(&store.0)
            .await?;
    let mut vars = HashMap::from([
        ("recipient_email".into(), recipient.into()),
        (
            "recipient_name".into(),
            doc["user_name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(recipient)
                .into(),
        ),
        (
            "site_name".into(),
            site.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("EasySub2api")
                .into(),
        ),
        (
            "order_id".into(),
            doc["id"].as_str().context("missing order identity")?.into(),
        ),
    ]);
    match event {
        Event::Recharge => {
            for (name, field) in [
                ("recharge_amount", "amount"),
                ("base_points", "base_points"),
                ("bonus_points", "bonus_points"),
                ("credited_points", "credited_points"),
                ("principal_amount_cny", "principal_amount"),
            ] {
                // Upstream formats notification display fields using %.2f.
                vars.insert(
                    name.into(),
                    format!(
                        "{:.2}",
                        doc[field].as_f64().context("invalid recharge amount")?
                    ),
                );
            }
            let wallet =
                sqlx::query_as::<_, Balances>("SELECT * FROM wallet_balances WHERE user_id=?")
                    .bind(user)
                    .fetch_optional(&store.0)
                    .await?;
            let balance = wallet
                .and_then(|w| w.amounts())
                .map(|[base, bonus, _, _, _]| {
                    format!(
                        "{:.2}",
                        (base.units() + bonus.units()) as f64 / 100_000_000.0
                    )
                })
                .unwrap_or_default();
            vars.insert("current_balance".into(), balance.clone());
            vars.insert("current_points".into(), balance);
        }
        Event::Subscription(zone) => {
            let group = doc["subscription_group_id"].as_str();
            let name: Option<String> = sqlx::query_scalar(
                "SELECT name FROM groups WHERE id=? AND deleted_at IS NULL AND trim(name)<>''",
            )
            .bind(group)
            .fetch_optional(&store.0)
            .await?;
            let expires:Option<i64>=sqlx::query_scalar("SELECT expires_at_us FROM user_subscriptions WHERE user_id=? AND group_id=? AND deleted_at IS NULL AND status='active' AND expires_at_us>? ORDER BY expires_at_us DESC,id LIMIT 1")
                .bind(user).bind(group).bind(chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros()).fetch_optional(&store.0).await?;
            vars.insert(
                "subscription_group".into(),
                name.unwrap_or_else(|| "Subscription".into()),
            );
            vars.insert(
                "subscription_days".into(),
                doc["subscription_days"]
                    .as_i64()
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
            );
            vars.insert(
                "expiry_time".into(),
                expires
                    .and_then(chrono::DateTime::from_timestamp_micros)
                    .map(|t| t.with_timezone(&zone).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default(),
            );
        }
    }
    let chinese = store.user_mail_chinese(user, recipient).await;
    settings::notification_message(store, event.name(), chinese, &vars).await
}
