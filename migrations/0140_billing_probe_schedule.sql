ALTER TABLE upstream_account_data ADD COLUMN probe_schedule_dirty INTEGER NOT NULL DEFAULT 1 CHECK(probe_schedule_dirty IN (0,1));
ALTER TABLE upstream_account_data ADD COLUMN probe_due_us INTEGER;
CREATE INDEX account_probe_dirty ON upstream_account_data(account_id) WHERE probe_schedule_dirty=1;
CREATE INDEX account_probe_due ON upstream_account_data(probe_due_us,account_id)
    WHERE probe_schedule_dirty=0 AND probe_due_us IS NOT NULL AND status='active';
CREATE TRIGGER invalidate_probe_schedule AFTER UPDATE OF envelope ON upstream_account_data
BEGIN
    UPDATE upstream_account_data SET probe_schedule_dirty=1 WHERE account_id=NEW.account_id;
END;
ALTER TABLE billing_probe_settings ADD COLUMN last_scan_minute INTEGER;
