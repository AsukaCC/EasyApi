-- A cutover can retain an ended call's control identity until its Redis key expires.
ALTER TABLE live_call_identities ADD COLUMN ended_mapping_until_ms INTEGER
    CHECK (ended_mapping_until_ms IS NULL OR
        (ended_mapping_until_ms > expires_ms AND closed_ms IS NULL AND heartbeat_ms IS NULL));

CREATE TRIGGER live_ended_mapping_immutable BEFORE UPDATE OF ended_mapping_until_ms ON live_call_identities
WHEN NEW.ended_mapping_until_ms IS NOT OLD.ended_mapping_until_ms
BEGIN SELECT RAISE(ABORT,'live mapping expiry is immutable'); END;
