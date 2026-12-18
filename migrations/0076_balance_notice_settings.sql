ALTER TABLE panel_settings ADD COLUMN balance_low_notify_enabled INTEGER NOT NULL DEFAULT 0 CHECK(balance_low_notify_enabled IN (0,1));
ALTER TABLE panel_settings ADD COLUMN balance_low_notify_threshold TEXT NOT NULL DEFAULT '0.00000000';
ALTER TABLE panel_settings ADD COLUMN balance_low_notify_recharge_url TEXT NOT NULL DEFAULT '';
