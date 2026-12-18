-- NULL means an old envelope has not been projected, not a zero-percent observation.
ALTER TABLE upstream_account_data ADD COLUMN quota_projection TEXT CHECK(json_valid(quota_projection) OR quota_projection IS NULL);
ALTER TABLE upstream_account_data ADD COLUMN temp_unschedulable_until INTEGER;
CREATE TABLE account_weekly_observation (
    account_id TEXT PRIMARY KEY NOT NULL REFERENCES upstream_account_data(account_id) ON DELETE CASCADE,
    used_percent REAL NOT NULL CHECK(used_percent BETWEEN 0 AND 100),
    observed_us INTEGER NOT NULL, reset_us INTEGER
) STRICT;
CREATE INDEX message_account_window ON message_calls(account_id,measured_us) WHERE state='settled';
CREATE INDEX legacy_account_window ON legacy_usage_history((doc->>'account_id'),measured_us);
