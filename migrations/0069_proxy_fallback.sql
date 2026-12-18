ALTER TABLE upstream_accounts ADD COLUMN proxy_fallback_origin_id TEXT REFERENCES upstream_proxies(id);
ALTER TABLE upstream_accounts ADD COLUMN parent_account_id TEXT REFERENCES upstream_accounts(id)
    CHECK(parent_account_id IS NULL OR parent_account_id != id);
ALTER TABLE upstream_accounts ADD COLUMN quota_dimension TEXT NOT NULL DEFAULT 'global'
    CHECK((quota_dimension='global' AND parent_account_id IS NULL)
       OR (quota_dimension='spark' AND parent_account_id IS NOT NULL));
CREATE UNIQUE INDEX current_account_spark_shadow ON upstream_accounts(parent_account_id)
    WHERE parent_account_id IS NOT NULL AND quota_dimension='spark' AND deleted_at IS NULL;

CREATE INDEX active_proxy_expiry ON upstream_proxies(expires_at,id)
    WHERE status='active' AND deleted_at IS NULL AND expires_at IS NOT NULL;
ALTER TABLE account_scheduler_events ADD COLUMN account_id TEXT;
-- Retain committed moves across a process stop before the sweep publishes its bulk event.
CREATE TABLE proxy_expiry_notifications (
    account_id TEXT PRIMARY KEY NOT NULL
) STRICT, WITHOUT ROWID;
