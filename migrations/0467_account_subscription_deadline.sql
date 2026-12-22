ALTER TABLE upstream_account_data ADD COLUMN subscription_deadline_at INTEGER;

-- Only existing primary accounts need the one-time snapshot after the key is loaded.
UPDATE upstream_account_data SET subscription_deadline_at = -1
WHERE account_id IN (
    SELECT id FROM upstream_accounts
    WHERE platform = 'openai' AND parent_account_id IS NULL
);
