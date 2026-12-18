//! Deliver transactional notices after the account decision and audit row commit.
use crate::{
    Store,
    settings::{self, mail_history::Candidate},
};
use serde_json::Value;
use std::collections::HashMap;

pub(super) async fn deliver(
    store: &Store,
    log: &Value,
    threshold: i64,
    on_hit: bool,
    just_banned: bool,
) {
    let id = log["id"].as_str().unwrap_or("");
    let email = log["user_email"].as_str().unwrap_or("").trim();
    let chinese = store
        .user_mail_chinese(log["user_id"].as_str().unwrap_or(""), email)
        .await;
    let site: Option<String> =
        sqlx::query_scalar("SELECT site_name FROM panel_settings WHERE singleton=1")
            .fetch_optional(&store.0)
            .await
            .ok()
            .flatten();
    let with_default = |name: &str| {
        log[name]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("-")
            .to_owned()
    };
    let vars = HashMap::from([
        (
            "site_name".into(),
            site.filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "EasySub2api".into()),
        ),
        ("recipient_email".into(), email.to_owned()),
        (
            "recipient_name".into(),
            email.split_once('@').map_or(email, |(s, _)| s).to_owned(),
        ),
        ("triggered_at".into(), with_default("created_at")),
        ("group_name".into(), with_default("group_name")),
        (
            "moderation_category".into(),
            with_default("highest_category"),
        ),
        (
            "moderation_score".into(),
            format!("{:.3}", log["highest_score"].as_f64().unwrap_or(0.0)),
        ),
        ("violation_count".into(), log["violation_count"].to_string()),
        ("ban_threshold".into(), threshold.to_string()),
    ]);
    for (should_send, event) in [
        (on_hit, "content_moderation.violation_notice"),
        (just_banned, "content_moderation.account_disabled"),
    ] {
        if should_send && send(store, id, email, event, chinese, &vars).await.is_err() {
            store.log_warning(
                "content_moderation.email",
                "Could not deliver moderation notice",
            );
        }
    }
}
async fn send(
    store: &Store,
    id: &str,
    email: &str,
    event: &str,
    chinese: bool,
    vars: &HashMap<String, String>,
) -> anyhow::Result<()> {
    let keys = Candidate::moderation(id, email, event);
    let sent: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM notification_email_history WHERE name IN (?,?))",
    )
    .bind(&keys.delivery)
    .bind(keys.old_delivery)
    .fetch_one(&store.0)
    .await?;
    if !sent {
        let (subject, html) =
            match settings::notification_message(store, event, chinese, vars).await {
                Ok(mail) => mail,
                Err(_) => settings::mail_templates::official_message(event, chinese, vars)?,
            };
        settings::deliver_prepared(store, email.into(), subject, html)
            .await
            .map_err(anyhow::Error::msg)?;
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("INSERT INTO notification_email_history(name,value) VALUES(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT DO NOTHING")
        .bind(&keys.delivery).execute(&mut *tx).await?;
    sqlx::query("UPDATE content_moderation_logs SET detail=json_set(detail,'$.email_sent',json('true')) WHERE id=?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
