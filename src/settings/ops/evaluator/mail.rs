use super::{Rule, Runtime, Section, Store, now_us, parse, read_raw};
use crate::settings::{self, mail_history::Candidate, ops::email::Email, smtp::escape};
use chrono::{DateTime, SecondsFormat};
use std::collections::{HashMap, VecDeque};

fn allow(attempts: &mut VecDeque<i64>, now: i64, limit: i64) -> bool {
    if limit <= 0 {
        return true;
    }
    while attempts.front().is_some_and(|t| *t <= now - 3_600_000_000) {
        attempts.pop_front();
    }
    if attempts.len() as i64 >= limit {
        return false;
    }
    attempts.push_back(now);
    true
}
fn severity(level: &str) -> u8 {
    match level {
        "critical" => 3,
        "warning" => 2,
        "info" => 1,
        _ => 0,
    }
}

struct Notice<'a> {
    rule: &'a Rule,
    id: &'a str,
    description: &'a str,
    value: f64,
    triggered: String,
}
impl Notice<'_> {
    async fn send(&self, store: &Store, email: &str) -> anyhow::Result<()> {
        let keys = Candidate::ops_alert(self.id, email);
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
        let site: String =
            sqlx::query_scalar("SELECT site_name FROM panel_settings WHERE singleton=1")
                .fetch_one(&store.0)
                .await?;
        let r = self.rule;
        let vars: HashMap<String, String> = [
            (
                "site_name",
                if site.trim().is_empty() {
                    "EasySub2api".into()
                } else {
                    site.trim().into()
                },
            ),
            ("recipient_email", email.into()),
            (
                "recipient_name",
                email
                    .split_once('@')
                    .map(|v| v.0)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(email)
                    .into(),
            ),
            ("alert_status", "firing".into()),
            ("rule_name", r.name.trim().into()),
            ("severity", r.severity.trim().into()),
            ("metric_type", r.metric_type.trim().into()),
            ("operator", r.operator.trim().into()),
            ("metric_value", format!("{:.2}", self.value)),
            ("threshold_value", format!("{:.2}", r.threshold)),
            ("triggered_at", self.triggered.clone()),
            ("alert_description", self.description.into()),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v))
        .collect();
        let chinese = store.mail_chinese(email).await;
        let (subject,html)=settings::notification_message(store,"ops.alert",chinese,&vars).await.unwrap_or_else(|_|{
            (format!("[Ops Alert][{}] {}",r.severity.trim(),r.name.trim()),
             format!("<h2>Ops Alert</h2><p><b>Rule</b>: {}</p><p><b>Severity</b>: {}</p><p><b>Status</b>: firing</p><p><b>Metric</b>: {} {} {:.2} (threshold {:.2})</p><p><b>Fired at</b>: {}</p><p><b>Description</b>: {}</p>",
             escape(&r.name),escape(&r.severity),escape(&r.metric_type),escape(&r.operator),self.value,r.threshold,self.triggered,escape(self.description)))
        });
        settings::deliver_prepared(store, email.into(), subject, html)
            .await
            .map_err(anyhow::Error::msg)?;
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("INSERT INTO notification_email_history(name,value) VALUES(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(name) DO NOTHING")
            .bind(keys.delivery).execute(&mut *tx).await?;
        sqlx::query("UPDATE ops_alert_events SET email_sent=1 WHERE id=?")
            .bind(self.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
pub(super) async fn notify(
    store: &Store,
    runtime: &Runtime,
    rule: &Rule,
    id: &str,
    description: &str,
    value: f64,
    fired: i64,
    attempts: &mut VecDeque<i64>,
) -> bool {
    if !rule.notify_email || runtime.muted(&rule.id, &rule.severity, now_us()) {
        return false;
    }
    let raw = {
        let Ok(mut db) = store.0.acquire().await else {
            return false;
        };
        let Ok(raw) = read_raw(&mut db, Section::Email.key()).await else {
            return false;
        };
        raw
    };
    let cfg = Email::stored(parse(raw.as_deref())).alert;
    let rank = match rule.severity.trim().to_ascii_uppercase().as_str() {
        "P0" => 3,
        "P1" => 2,
        _ => 1,
    };
    if !cfg.enabled || rank < severity(&cfg.min_severity.to_ascii_lowercase()) {
        return false;
    }
    let Some(time) = DateTime::from_timestamp_micros(fired) else {
        return false;
    };
    let notice = Notice {
        rule,
        id,
        description,
        value,
        triggered: time.to_rfc3339_opts(SecondsFormat::Secs, true),
    };
    let mut sent = false;
    for email in cfg
        .recipients
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        if allow(attempts, now_us(), cfg.rate_limit_per_hour)
            && notice.send(store, email).await.is_ok()
        {
            sent = true
        }
    }
    sent
}
