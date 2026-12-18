ALTER TABLE balance_low_alerts ADD COLUMN ready_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE balance_low_alerts ADD COLUMN claim_token TEXT NOT NULL DEFAULT '';
DROP INDEX balance_low_alerts_pending;
CREATE INDEX balance_low_alerts_pending ON balance_low_alerts(ready_at,id) WHERE delivered_at IS NULL;
