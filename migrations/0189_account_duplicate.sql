ALTER TABLE upstream_accounts ADD COLUMN duplicate_operation_id TEXT;
CREATE UNIQUE INDEX upstream_account_duplicate_live ON upstream_accounts(duplicate_operation_id)
    WHERE duplicate_operation_id IS NOT NULL AND deleted_at IS NULL;
