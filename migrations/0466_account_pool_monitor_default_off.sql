-- 0465 did not distinguish its automatic opt-in from an explicit choice.
ALTER TABLE account_pool_monitor DROP COLUMN enabled;
ALTER TABLE account_pool_monitor ADD COLUMN enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1));

-- Prevent an interrupted scheduled run from resuming on upgrade.
UPDATE account_pool_monitor SET running = 0 WHERE singleton = 1;
