ALTER TABLE panel_settings ADD COLUMN subscription_expiry_notify_enabled INTEGER
    CHECK (subscription_expiry_notify_enabled IN (0, 1));
