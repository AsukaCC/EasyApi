ALTER TABLE message_calls ADD COLUMN meter_account INTEGER NOT NULL DEFAULT 0 CHECK(meter_account IN (0,1));
