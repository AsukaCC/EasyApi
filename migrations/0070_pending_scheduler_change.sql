-- Entries written by older services have no known pending deduplication key.
ALTER TABLE account_scheduler_events ADD COLUMN dedup_key TEXT;
CREATE UNIQUE INDEX pending_scheduler_change ON account_scheduler_events(dedup_key)
    WHERE dedup_key IS NOT NULL;
