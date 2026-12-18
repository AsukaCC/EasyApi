-- Each gateway selection reads the current membership and eligibility in SQLite.
-- Maintain platform and active-account candidate indexes in the producer transaction.
CREATE INDEX scheduler_live_platform ON upstream_accounts(platform,id) WHERE deleted_at IS NULL;
CREATE INDEX scheduler_active_account ON upstream_account_data(account_id) WHERE status='active' AND schedulable;

-- Older rows, including notifications written before dedup_key existed, begin pending.
-- A per-row acknowledgement survives restart and permits integer rowid reuse.
ALTER TABLE account_scheduler_events ADD COLUMN consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0,1));
ALTER TABLE group_scheduler_events ADD COLUMN consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0,1));
ALTER TABLE group_scheduler_events ADD COLUMN dedup_key TEXT;
CREATE UNIQUE INDEX pending_group_change ON group_scheduler_events(dedup_key) WHERE dedup_key IS NOT NULL;
CREATE INDEX scheduler_pending_account ON account_scheduler_events(id) WHERE consumed=0;
CREATE INDEX scheduler_pending_group ON group_scheduler_events(id) WHERE consumed=0;
CREATE INDEX scheduler_consumed_account ON account_scheduler_events(created_at,id) WHERE consumed=1;
CREATE INDEX scheduler_consumed_group ON group_scheduler_events(created_at,id) WHERE consumed=1;
