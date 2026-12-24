-- A due cooldown still blocks traffic until its own retest has finished.
-- Leave the operator's status, schedulable flag and other cooldowns intact.
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_cooldown_until_us INTEGER;
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_cooldown_reason TEXT
    CHECK (fingerprint_cooldown_reason IN ('mismatch', 'timeout'));
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_retest_options BLOB;
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_retest_id TEXT;
ALTER TABLE upstream_account_data ADD COLUMN fingerprint_recheck_us INTEGER;
CREATE INDEX account_fingerprint_rechecks ON upstream_account_data(fingerprint_recheck_us, account_id)
    WHERE fingerprint_recheck_us IS NOT NULL;
