-- The channel may be edited or deleted before a terminal frame or crash recovery.
ALTER TABLE message_calls ADD COLUMN channel_id TEXT;
ALTER TABLE message_calls ADD COLUMN account_stats_source TEXT
    CHECK ((channel_id IS NULL AND account_stats_source IS NULL)
        OR (channel_id IS NOT NULL AND account_stats_source IS NOT NULL AND account_stats_source IN ('catalog','customer')));
ALTER TABLE message_calls ADD COLUMN account_catalog_version TEXT
    CHECK (account_catalog_version IS NULL OR account_stats_source IS 'catalog');
ALTER TABLE message_calls ADD COLUMN account_stats_cost TEXT
    CHECK (account_stats_cost IS NULL OR (channel_id IS NOT NULL AND state='settled'));

CREATE TRIGGER message_call_channel_identity BEFORE UPDATE OF channel_id,account_stats_source,account_catalog_version ON message_calls
WHEN NEW.channel_id IS NOT OLD.channel_id OR NEW.account_stats_source IS NOT OLD.account_stats_source
    OR NEW.account_catalog_version IS NOT OLD.account_catalog_version
BEGIN
    SELECT RAISE(ABORT,'admitted channel policy is immutable');
END;
CREATE TRIGGER settled_account_stats_cost BEFORE UPDATE OF account_stats_cost ON message_calls
WHEN OLD.state='settled' AND NEW.account_stats_cost IS NOT OLD.account_stats_cost
BEGIN
    SELECT RAISE(ABORT,'settled account cost is immutable');
END;
