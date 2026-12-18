ALTER TABLE panel_settings ADD COLUMN api_base_url TEXT NOT NULL DEFAULT '';
ALTER TABLE subscription_expiry_reminders ADD COLUMN ready_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE subscription_expiry_reminders ADD COLUMN claim_token TEXT NOT NULL DEFAULT '';
CREATE INDEX subscription_reminders_ready ON subscription_expiry_reminders(ready_at)
    WHERE delivered_at IS NULL;
