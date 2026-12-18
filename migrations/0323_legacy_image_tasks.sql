-- The source record advertises a Unix-second deadline. Redis independently
-- refreshes its physical TTL on status updates (including cancellation).
ALTER TABLE image_tasks ADD COLUMN legacy_expiry_ms INTEGER;
ALTER TABLE image_tasks ADD COLUMN retention_ms INTEGER GENERATED ALWAYS AS
    (coalesce(legacy_expiry_ms, expires_at * 1000)) VIRTUAL;
CREATE INDEX image_tasks_retention ON image_tasks(retention_ms);
ALTER TABLE image_tasks ADD COLUMN legacy_endpoint_absent INTEGER NOT NULL DEFAULT 0;
ALTER TABLE image_tasks ADD COLUMN cancel_requested_at INTEGER;

CREATE TABLE legacy_image_requests (
    task_id TEXT PRIMARY KEY REFERENCES image_tasks(id) ON DELETE CASCADE,
    envelope BLOB NOT NULL
);
CREATE TRIGGER image_tasks_release_legacy_request
AFTER UPDATE OF payload_key,status ON image_tasks
WHEN OLD.payload_key = '' AND (NEW.payload_key != '' OR NEW.status = 'completed')
BEGIN
    DELETE FROM legacy_image_requests WHERE task_id = NEW.id;
END;
