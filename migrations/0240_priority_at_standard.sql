ALTER TABLE message_calls ADD COLUMN priority_at_standard INTEGER NOT NULL DEFAULT 0
    CHECK (priority_at_standard = 0 OR
           (priority_at_standard = 1 AND responses_service_tier IS 'priority'));

CREATE TRIGGER message_call_priority_at_standard_identity
BEFORE UPDATE OF priority_at_standard ON message_calls
WHEN NEW.priority_at_standard IS NOT OLD.priority_at_standard
BEGIN
    SELECT RAISE(ABORT, 'message call priority pricing is immutable');
END;
