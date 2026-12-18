use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
pub(crate) struct Candidate {
    pub id: String,
    pub recipient: String,
    pub(crate) preference: String,
    pub(crate) old_preference: String,
    pub(crate) delivery: String,
    pub(crate) old_delivery: String,
}

impl Candidate {
    pub(crate) fn subscription(id: String, recipient: String, days: i64) -> Self {
        Self::new(
            id,
            recipient,
            "subscription.expiry_reminder",
            "user_subscription",
            &format!("{days}d"),
        )
    }
    pub(crate) fn balance(id: String, recipient: String, day: &str) -> Self {
        Self::new(id, recipient, "balance.low", "balance_low", day)
    }
    pub(crate) fn moderation(id: &str, recipient: &str, event: &str) -> Self {
        Self::new(id.into(), recipient.into(), event, "content_moderation", "")
    }
    pub(crate) fn ops_alert(id: &str, recipient: &str) -> Self {
        Self::new(id.into(), recipient.into(), "ops.alert", "ops_alert", "")
    }
    pub(crate) fn payment(id: &str, recipient: &str, event: &str) -> Self {
        Self::new(id.into(), recipient.into(), event, "payment_order", "")
    }
    fn new(id: String, recipient: String, event: &str, source: &str, reminder: &str) -> Self {
        let email = crate::user_directory::normalized(&recipient);
        let hash = |s: &str| hex::encode(Sha256::digest(s.as_bytes()));
        let email_hash = hash(&email);
        let safe_id: String = crate::user_directory::normalized(&id)
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let preference = crate::settings::unsubscribe::preference_key(event, &email);
        let delivery = hash(&format!(
            "{event}\0{source}\0{safe_id}\0{email}\0{reminder}"
        ));
        Self {
            id,
            recipient,
            preference,
            old_preference: format!("notification_email_preference:{event}:{email_hash}"),
            delivery: format!("notification_email_delivery:v2:{delivery}"),
            old_delivery: format!(
                "notification_email_delivery:{event}:{source}:{safe_id}:{email_hash}{}{}",
                if reminder.is_empty() { "" } else { ":" },
                reminder
            ),
        }
    }
}
