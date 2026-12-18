use crate::{
    Store,
    settings::{self, mail_history::Candidate},
};
use std::time::Duration;

#[cfg(test)]
mod tests;

#[derive(sqlx::FromRow)]
struct Job {
    id: i64,
    user_id: String,
    recipient: String,
    reminder_day: String,
    balance: String,
    threshold: String,
    recharge_url: String,
    claim_token: String,
}

async fn claim(store: &Store) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as("UPDATE balance_low_alerts SET ready_at=unixepoch()+120,claim_token=?
        WHERE id=(SELECT id FROM balance_low_alerts WHERE delivered_at IS NULL AND ready_at<=unixepoch()
          AND EXISTS(SELECT 1 FROM smtp_settings WHERE singleton=1 AND trim(host)<>'') ORDER BY ready_at,id LIMIT 1)
        RETURNING id,user_id,recipient,reminder_day,balance,threshold,recharge_url,claim_token")
        .bind(uuid::Uuid::now_v7().to_string()).fetch_optional(&store.0).await
}

impl Job {
    fn keys(&self) -> Candidate {
        Candidate::balance(
            self.user_id.clone(),
            self.recipient.clone(),
            &self.reminder_day,
        )
    }

    async fn current(
        &self,
        store: &Store,
        keys: &Candidate,
    ) -> Result<Option<(String, String)>, sqlx::Error> {
        sqlx::query_as("SELECT CASE WHEN u.username='' THEN u.email ELSE u.username END,p.site_name
            FROM balance_low_alerts a JOIN users u ON u.id=a.user_id JOIN user_directory_profiles d ON d.user_id=u.id
            JOIN panel_settings p ON p.singleton=1 WHERE a.id=? AND a.claim_token=? AND a.ready_at>unixepoch()
            AND a.delivered_at IS NULL AND u.deleted_at IS NULL AND p.balance_low_notify_enabled AND d.notify_enabled
            AND EXISTS(SELECT 1 FROM json_each(d.notice_emails) e WHERE CASE WHEN e.type='object' THEN
                json_type(e.value,'$.verified')='true' AND coalesce(json_type(e.value,'$.disabled'),'false')='false'
                AND json_extract(e.value,'$.email')=a.recipient COLLATE directory_email ELSE 0 END)
            AND coalesce((SELECT value FROM notification_email_history WHERE name=?),(SELECT value FROM notification_email_history WHERE name=?),'')<>'unsubscribed' COLLATE directory_email
            AND NOT EXISTS(SELECT 1 FROM notification_email_history WHERE name IN (?,?))")
            .bind(self.id).bind(&self.claim_token).bind(&keys.preference).bind(&keys.old_preference).bind(&keys.delivery).bind(&keys.old_delivery).fetch_optional(&store.0).await
    }

    async fn accepted(&self, store: &Store, keys: &Candidate) -> Result<(), sqlx::Error> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("INSERT INTO notification_email_history VALUES(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(name) DO NOTHING")
            .bind(&keys.delivery).execute(&mut *tx).await?;
        sqlx::query("UPDATE balance_low_alerts SET delivered_at=unixepoch(),claim_token='' WHERE id=? AND claim_token=?")
            .bind(self.id).bind(&self.claim_token).execute(&mut *tx).await?;
        tx.commit().await
    }

    async fn process(&self, store: &Store) -> anyhow::Result<()> {
        let keys = self.keys();
        let Some((name, site)) = self.current(store, &keys).await? else {
            sqlx::query("DELETE FROM balance_low_alerts WHERE id=? AND claim_token=? AND delivered_at IS NULL")
                .bind(self.id).bind(&self.claim_token).execute(&store.0).await?;
            return Ok(());
        };
        let chinese = store
            .user_mail_chinese(&self.user_id, &self.recipient)
            .await;
        let unsubscribe = store
            .unsubscribe_url(&self.recipient, "balance.low")
            .await?;
        let site = if site.trim().is_empty() {
            "EasySub2api"
        } else {
            site.trim()
        };
        let fields = [
            ("site_name", site),
            ("recipient_name", &name),
            ("recipient_email", &self.recipient),
            ("current_balance", &self.balance),
            ("current_points", &self.balance),
            ("threshold", &self.threshold),
            ("threshold_points", &self.threshold),
            ("recharge_url", &self.recharge_url),
            ("unsubscribe_url", unsubscribe.as_str()),
        ];
        let (subject, html) = settings::balance_low_message(store, chinese, &fields).await?;
        if self.current(store, &keys).await?.is_some() {
            settings::deliver_prepared(store, self.recipient.clone(), subject, html)
                .await
                .map_err(anyhow::Error::msg)?;
            self.accepted(store, &keys).await?;
        }
        Ok(())
    }
}

pub async fn run_balance_alerts(store: &Store) {
    loop {
        match claim(store).await {
            Ok(Some(job)) => {
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(90), job.process(store)).await,
                    Ok(Ok(()))
                ) {
                    eprintln!("Low balance email delivery deferred");
                }
            }
            result => {
                if result.is_err() {
                    eprintln!("Low balance email scan deferred")
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}
