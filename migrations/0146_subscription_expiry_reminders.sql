CREATE TABLE subscription_expiry_reminders (
    subscription_id TEXT NOT NULL REFERENCES user_subscriptions(id) ON DELETE CASCADE,
    days INTEGER NOT NULL CHECK(days IN (7,3,1)),
    recipient TEXT NOT NULL,
    delivered_at INTEGER,
    PRIMARY KEY(subscription_id,days,recipient)
) STRICT, WITHOUT ROWID;
CREATE INDEX subscription_reminders_pending ON subscription_expiry_reminders(subscription_id,days)
    WHERE delivered_at IS NULL;
