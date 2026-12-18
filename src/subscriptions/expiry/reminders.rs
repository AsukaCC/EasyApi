use crate::Store;
pub(super) mod delivery;
use crate::settings::mail_history as history;

#[cfg(test)]
mod tests;

const DAY_US: i64 = 86_400_000_000;

pub(super) async fn enqueue(store: &Store, now: i64) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "DELETE FROM subscription_expiry_reminders AS r WHERE r.delivered_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM user_subscriptions s
             JOIN users u ON u.id=s.user_id AND u.deleted_at IS NULL
             JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL
             WHERE s.id=r.subscription_id AND s.status='active' AND s.deleted_at IS NULL
               AND u.email=r.recipient COLLATE directory_email
               AND s.expires_at_us>?1+(r.days-1)*?2 AND s.expires_at_us<=?1+r.days*?2
               AND EXISTS(SELECT 1 FROM panel_settings WHERE singleton=1 AND coalesce(subscription_expiry_notify_enabled,1))
               AND EXISTS(SELECT 1 FROM smtp_settings WHERE singleton=1 AND trim(host)<>''))"
    ).bind(now).bind(DAY_US).execute(&store.0).await?;
    let mut count = 0;
    // Positive remaining durations round up to whole 24-hour periods in Go.
    for days in [1, 3, 7] {
        let lower = now.saturating_add((days - 1) * DAY_US);
        let upper = now.saturating_add(days * DAY_US);
        let mut after = (lower, String::new());
        loop {
            let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
            let rows: Vec<(i64, String, String)> = sqlx::query_as(
                "SELECT s.expires_at_us,s.id,u.email FROM user_subscriptions s
             JOIN users u ON u.id=s.user_id AND u.deleted_at IS NULL
             JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL
             WHERE s.status='active' AND s.deleted_at IS NULL
               AND s.expires_at_us>?2 AND s.expires_at_us<=?3
               AND u.email<>'' COLLATE directory_email
               AND EXISTS(SELECT 1 FROM panel_settings WHERE singleton=1
                          AND coalesce(subscription_expiry_notify_enabled,1))
               AND EXISTS(SELECT 1 FROM smtp_settings WHERE singleton=1 AND trim(host)<>'')
               AND NOT EXISTS(SELECT 1 FROM subscription_expiry_reminders r
                              WHERE r.subscription_id=s.id AND r.days=?1
                                AND r.recipient=u.email COLLATE directory_email)
               AND (s.expires_at_us,s.id)>(?4,?5)
             ORDER BY s.expires_at_us,s.id LIMIT 200",
            )
            .bind(days)
            .bind(lower)
            .bind(upper)
            .bind(after.0)
            .bind(&after.1)
            .fetch_all(&mut *tx)
            .await?;
            let more = rows.len() == 200;
            if let Some((expiry, id, _)) = rows.last() {
                after = (*expiry, id.clone());
                let candidates: Vec<_> = rows
                    .into_iter()
                    .map(|(_, id, email)| history::Candidate::subscription(id, email, days))
                    .collect();
                // The v2 preference takes precedence even when its value is empty.
                // Either delivery key suppresses a repeat, regardless of its stored value.
                count+=sqlx::query(
                    "INSERT INTO subscription_expiry_reminders(subscription_id,days,recipient)
                     SELECT c.value->>'id',?2,c.value->>'recipient' FROM json_each(?1) c
                     LEFT JOIN notification_email_history p ON p.name=c.value->>'preference'
                     LEFT JOIN notification_email_history old ON old.name=c.value->>'old_preference'
                     WHERE coalesce(p.value,old.value,'')<>'unsubscribed' COLLATE directory_email
                       AND NOT EXISTS(SELECT 1 FROM notification_email_history h
                                      WHERE h.name IN (c.value->>'delivery',c.value->>'old_delivery'))"
                ).bind(serde_json::to_string(&candidates).map_err(|e|sqlx::Error::Encode(Box::new(e)))?)
                    .bind(days).execute(&mut *tx).await?.rows_affected();
            }
            tx.commit().await?;
            if !more {
                break;
            }
        }
    }
    Ok(count)
}
