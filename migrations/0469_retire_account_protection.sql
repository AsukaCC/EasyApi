ALTER TABLE legacy_account_kinds DROP COLUMN protection_snapshot;

-- Account extras are encrypted. Resume the cleanup after opening the session key.
CREATE TABLE account_extra_cleanup (
    account_id TEXT PRIMARY KEY REFERENCES upstream_account_data(account_id) ON DELETE CASCADE
) STRICT;
INSERT INTO account_extra_cleanup SELECT account_id FROM upstream_account_data;
