ALTER TABLE account_quota_alerts ADD COLUMN ready_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE account_quota_alerts ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
DROP INDEX account_quota_alerts_pending;
CREATE INDEX account_quota_alerts_pending ON account_quota_alerts(ready_at,id) WHERE delivered_at IS NULL;
