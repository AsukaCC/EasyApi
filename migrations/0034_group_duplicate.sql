-- Existing local bindings had the fixed CreateGroup/EditGroup default priority.
ALTER TABLE upstream_account_groups ADD COLUMN priority INTEGER NOT NULL DEFAULT 50;
ALTER TABLE groups ADD COLUMN default_validity_days INTEGER DEFAULT 0;
UPDATE groups SET default_validity_days=NULL WHERE EXISTS(SELECT 1 FROM installation WHERE native_dispatch=0);
UPDATE groups SET default_validity_days=30 WHERE id='00000000-0000-7000-8000-000000000001' AND default_validity_days IS NOT NULL;
ALTER TABLE groups ADD COLUMN duplicate_operation_id TEXT;
CREATE UNIQUE INDEX group_duplicate_live ON groups(duplicate_operation_id) WHERE duplicate_operation_id IS NOT NULL AND deleted_at IS NULL;

-- Temporary response cache is distinct from the durable operation ID above.
CREATE TABLE group_duplicate_receipts (
    key_digest BLOB PRIMARY KEY CHECK(length(key_digest)=32), operation_id TEXT NOT NULL,
    response TEXT CHECK(response IS NULL OR json_valid(response)), retry_at INTEGER NOT NULL DEFAULT 0,
    expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX group_duplicate_receipt_expiry ON group_duplicate_receipts(expires_at);
CREATE TABLE group_scheduler_events (
    id INTEGER PRIMARY KEY, event_type TEXT NOT NULL, group_id TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
