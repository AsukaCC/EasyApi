CREATE TABLE balance_low_alerts (
    id INTEGER PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    reminder_day TEXT NOT NULL,
    recipient TEXT NOT NULL,
    recipient_key TEXT NOT NULL,
    balance TEXT NOT NULL,
    threshold TEXT NOT NULL,
    recharge_url TEXT NOT NULL,
    delivered_at INTEGER,
    UNIQUE(user_id,reminder_day,recipient_key)
) STRICT;
CREATE INDEX balance_low_alerts_pending ON balance_low_alerts(id) WHERE delivered_at IS NULL;
