-- NULL marks a pre-upgrade or unprojected account. Empty means no shared group.
ALTER TABLE upstream_account_data ADD COLUMN opencode_usage_group TEXT
    CHECK (opencode_usage_group IS NULL OR length(opencode_usage_group) IN (0,64));
CREATE INDEX upstream_account_opencode_usage_group ON upstream_account_data(opencode_usage_group,account_id)
    WHERE opencode_usage_group IS NOT NULL AND opencode_usage_group <> '';
CREATE INDEX upstream_account_opencode_unprojected ON upstream_account_data(account_id)
    WHERE opencode_usage_group IS NULL;
