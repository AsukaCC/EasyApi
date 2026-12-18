use super::{DAY_US, history::Candidate};
use crate::{Store, settings};
use chrono_tz::Tz;
use std::time::Duration;

#[cfg(test)]
mod tests;

#[derive(sqlx::FromRow)]
struct Job {
    subscription_id: String,
    recipient: String,
    days: i64,
    claim_token: String,
}

#[derive(sqlx::FromRow)]
struct Current {
    user_id: String,
    email: String,
    username: String,
    group_name: String,
    expires_at_us: i64,
    site_name: String,
}

async fn claim(store: &Store) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as("UPDATE subscription_expiry_reminders SET ready_at=unixepoch()+120,claim_token=?
        WHERE (subscription_id,days,recipient)=(SELECT subscription_id,days,recipient FROM subscription_expiry_reminders
            WHERE delivered_at IS NULL AND ready_at<=unixepoch() ORDER BY ready_at,subscription_id,days,recipient LIMIT 1)
        RETURNING subscription_id,recipient,days,claim_token")
        .bind(uuid::Uuid::now_v7().to_string()).fetch_optional(&store.0).await
}

impl Job {
    fn keys(&self) -> Candidate {
        Candidate::subscription(
            self.subscription_id.clone(),
            self.recipient.clone(),
            self.days,
        )
    }
    async fn current(
        &self,
        store: &Store,
        keys: &Candidate,
    ) -> Result<Option<Current>, sqlx::Error> {
        sqlx::query_as("SELECT s.user_id,u.email,u.username,g.name AS group_name,s.expires_at_us,p.site_name
            FROM subscription_expiry_reminders r JOIN user_subscriptions s ON s.id=r.subscription_id
            JOIN users u ON u.id=s.user_id JOIN groups g ON g.id=s.group_id
            JOIN panel_settings p ON p.singleton=1 JOIN smtp_settings m ON m.singleton=1
            WHERE r.subscription_id=?1 AND r.days=?2 AND r.recipient=?3 AND r.claim_token=?4
              AND r.delivered_at IS NULL AND r.ready_at>unixepoch()
              AND s.status='active' AND s.deleted_at IS NULL AND u.deleted_at IS NULL AND g.deleted_at IS NULL
              AND u.email=r.recipient COLLATE directory_email AND coalesce(p.subscription_expiry_notify_enabled,1) AND trim(m.host)<>''
              AND s.expires_at_us>?5+(?2-1)*?6 AND s.expires_at_us<=?5+?2*?6
              AND coalesce((SELECT value FROM notification_email_history WHERE name=?7),
                           (SELECT value FROM notification_email_history WHERE name=?8),'')<>'unsubscribed' COLLATE directory_email
              AND NOT EXISTS(SELECT 1 FROM notification_email_history WHERE name IN (?9,?10))")
            .bind(&self.subscription_id).bind(self.days).bind(&self.recipient).bind(&self.claim_token)
            .bind(super::super::now_us()).bind(DAY_US).bind(&keys.preference).bind(&keys.old_preference)
            .bind(&keys.delivery).bind(&keys.old_delivery).fetch_optional(&store.0).await
    }
    async fn accepted(&self, store: &Store, keys: &Candidate) -> Result<(), sqlx::Error> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        // SMTP has accepted this identity even if its pending row expired during delivery.
        sqlx::query("INSERT INTO notification_email_history VALUES(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(name) DO NOTHING")
            .bind(&keys.delivery).execute(&mut *tx).await?;
        sqlx::query("UPDATE subscription_expiry_reminders SET delivered_at=unixepoch(),claim_token='' WHERE subscription_id=? AND days=? AND recipient=? AND claim_token=?")
            .bind(&self.subscription_id).bind(self.days).bind(&self.recipient).bind(&self.claim_token).execute(&mut *tx).await?;
        tx.commit().await
    }
    async fn process(&self, store: &Store, zone: Tz) -> anyhow::Result<()> {
        let keys = self.keys();
        let Some(c) = self.current(store, &keys).await? else {
            sqlx::query("DELETE FROM subscription_expiry_reminders WHERE subscription_id=? AND days=? AND recipient=? AND claim_token=? AND delivered_at IS NULL")
                .bind(&self.subscription_id).bind(self.days).bind(&self.recipient).bind(&self.claim_token).execute(&store.0).await?;
            return Ok(());
        };
        let email = c.email.trim();
        let link = store
            .unsubscribe_url(email, "subscription.expiry_reminder")
            .await?;
        let chinese = store.user_mail_chinese(&c.user_id, email).await;
        let expiry = chrono::DateTime::from_timestamp_micros(c.expires_at_us)
            .ok_or_else(|| anyhow::anyhow!("invalid subscription expiry"))?
            .with_timezone(&zone)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        let days = self.days.to_string();
        let name = if c.username.trim().is_empty() {
            email
        } else {
            &c.username
        };
        let site = if c.site_name.trim().is_empty() {
            "EasySub2api"
        } else {
            c.site_name.trim()
        };
        let (subject, html) = settings::expiry_message(
            store,
            chinese,
            &[
                ("site_name", site),
                ("recipient_name", name),
                ("recipient_email", email),
                ("subscription_group", &c.group_name),
                ("days_remaining", &days),
                ("expiry_time", &expiry),
                ("unsubscribe_url", &link),
            ],
        )
        .await?;
        if self.current(store, &keys).await?.is_some() {
            settings::deliver_prepared(store, email.to_owned(), subject, html)
                .await
                .map_err(anyhow::Error::msg)?;
            self.accepted(store, &keys).await?;
        }
        Ok(())
    }
}

pub async fn run_expiry_reminders(store: &Store, zone: Tz) {
    loop {
        match claim(store).await {
            Ok(Some(job)) => {
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(90), job.process(store, zone)).await,
                    Ok(Ok(()))
                ) {
                    eprintln!("Subscription reminder delivery deferred");
                }
            }
            result => {
                if result.is_err() {
                    eprintln!("Subscription reminder scan deferred")
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}
