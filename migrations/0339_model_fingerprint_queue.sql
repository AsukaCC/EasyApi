-- Discover queued snapshots through the existing bounded inspection of encrypted exports.
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_queued_us INTEGER;
CREATE INDEX account_fingerprint_queue ON upstream_account_data(fingerprint_queued_us,account_id)
    WHERE fingerprint_queued_us IS NOT NULL;
UPDATE upstream_account_data SET fingerprint_check_us=0 WHERE fingerprint_check_us IS NOT NULL;
