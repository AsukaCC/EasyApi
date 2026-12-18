CREATE TABLE account_quota_alerts (
    id INTEGER PRIMARY KEY,
    account_id TEXT NOT NULL,
    account_name TEXT NOT NULL,
    platform TEXT NOT NULL,
    dimension TEXT NOT NULL CHECK(dimension IN ('daily','weekly','total')),
    reminder_day TEXT NOT NULL,
    recipient TEXT NOT NULL,
    recipient_key TEXT NOT NULL,
    used TEXT NOT NULL,
    quota_limit TEXT NOT NULL,
    threshold TEXT NOT NULL,
    percentage INTEGER NOT NULL CHECK(percentage IN (0,1)),
    delivered_at INTEGER,
    UNIQUE(account_id,dimension,reminder_day,recipient_key)
) STRICT;
CREATE INDEX account_quota_alerts_pending ON account_quota_alerts(id) WHERE delivered_at IS NULL;
