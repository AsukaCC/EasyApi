-- The sideband grant lasts until expires_ms. The concurrency claim lasts for
-- 60 seconds after the last observed heartbeat (Redis TIME uses whole seconds).
ALTER TABLE live_call_identities ADD COLUMN heartbeat_ms INTEGER
    CHECK (heartbeat_ms IS NULL OR (heartbeat_ms >= created_ms AND heartbeat_ms < expires_ms));
ALTER TABLE live_call_identities ADD COLUMN lease_until_ms INTEGER GENERATED ALWAYS AS
    (min(expires_ms, (coalesce(heartbeat_ms, created_ms) / 1000 + 60) * 1000)) VIRTUAL;

-- An expired or closed lease cannot be revived by a late controller.
CREATE TRIGGER live_heartbeat_monotonic BEFORE UPDATE OF heartbeat_ms ON live_call_identities
WHEN NEW.heartbeat_ms IS NOT OLD.heartbeat_ms AND
    (OLD.closed_ms IS NOT NULL OR NEW.closed_ms IS NOT NULL OR NEW.heartbeat_ms IS NULL
     OR NEW.heartbeat_ms < coalesce(OLD.heartbeat_ms, OLD.created_ms)
     OR NEW.heartbeat_ms >= OLD.lease_until_ms
     OR NEW.heartbeat_ms > CAST(round(unixepoch('subsec') * 1000) AS INTEGER)
     OR CAST(round(unixepoch('subsec') * 1000) AS INTEGER) >= OLD.lease_until_ms)
BEGIN SELECT RAISE(ABORT,'live lease expired or invalid heartbeat'); END;

DROP INDEX live_open_owner_expiry;
CREATE INDEX live_open_owner_lease ON live_call_identities(user_id,lease_until_ms,key_id)
    WHERE closed_ms IS NULL;
