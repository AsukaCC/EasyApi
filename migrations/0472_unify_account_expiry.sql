-- Preserve renewals. A pending 0467 snapshot only fills a missing expiry.
UPDATE upstream_account_data
SET expires_at = subscription_deadline_at
WHERE subscription_deadline_at > 0
   OR (subscription_deadline_at = -1 AND expires_at IS NULL);

ALTER TABLE upstream_account_data DROP COLUMN subscription_deadline_at;

-- Spark accounts inherit the parent's expiry for listing, filtering and scheduling.
UPDATE upstream_account_data AS child
SET expires_at = parent.expires_at
FROM upstream_accounts AS a
JOIN upstream_account_data AS parent ON parent.account_id = a.parent_account_id
WHERE child.account_id = a.id AND a.quota_dimension = 'spark';

CREATE TRIGGER spark_inherit_expiry
AFTER INSERT ON upstream_account_data
WHEN EXISTS (SELECT 1 FROM upstream_accounts
             WHERE id = NEW.account_id AND quota_dimension = 'spark' AND parent_account_id IS NOT NULL)
BEGIN
    UPDATE upstream_account_data SET expires_at = (
        SELECT parent.expires_at FROM upstream_accounts a
        JOIN upstream_account_data parent ON parent.account_id = a.parent_account_id
        WHERE a.id = NEW.account_id
    ) WHERE account_id = NEW.account_id;
END;

CREATE TRIGGER spark_sync_expiry
AFTER UPDATE OF expires_at ON upstream_account_data
WHEN OLD.expires_at IS NOT NEW.expires_at
BEGIN
    UPDATE upstream_account_data SET expires_at = NEW.expires_at
    WHERE account_id IN (SELECT id FROM upstream_accounts
                         WHERE parent_account_id = NEW.account_id AND quota_dimension = 'spark');
END;
