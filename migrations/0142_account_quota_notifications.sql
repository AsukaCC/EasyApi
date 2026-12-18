ALTER TABLE panel_settings ADD COLUMN account_quota_notify_enabled INTEGER NOT NULL DEFAULT 0 CHECK(account_quota_notify_enabled IN (0,1));
ALTER TABLE panel_settings ADD COLUMN account_quota_notify_emails TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(account_quota_notify_emails) AND json_type(account_quota_notify_emails)='array');
