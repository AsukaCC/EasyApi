-- Zero schedules discovery of existing and newly imported encrypted account data.
-- NULL means the last inspected envelope contained no fingerprint.
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_check_us INTEGER DEFAULT 0;
CREATE INDEX account_fingerprint_check ON upstream_account_data(fingerprint_check_us,account_id)
    WHERE fingerprint_check_us IS NOT NULL;
CREATE TRIGGER invalidate_fingerprint_check AFTER UPDATE OF envelope ON upstream_account_data
BEGIN
    UPDATE upstream_account_data
    SET fingerprint_check_us=min(coalesce(fingerprint_check_us,unixepoch()*1000000),unixepoch()*1000000)
    WHERE account_id=NEW.account_id;
END;
