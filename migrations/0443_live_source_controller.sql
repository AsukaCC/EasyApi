-- Preserve the controller observed in Redis separately from the local close time.
-- Older candidates may contain no source controller evidence.
ALTER TABLE live_call_identities ADD COLUMN source_controller TEXT
    CHECK (source_controller IN ('pending','observer','proxy','closed'));

CREATE TRIGGER live_source_controller_immutable BEFORE UPDATE OF source_controller ON live_call_identities
WHEN OLD.source_controller IS NOT NULL AND NEW.source_controller IS NOT OLD.source_controller
BEGIN SELECT RAISE(ABORT,'source Live controller is immutable'); END;

CREATE INDEX live_source_controller_backfill ON live_call_identities(call_hash)
    WHERE source_controller IS NULL AND closed_ms IS NULL
    AND (source_mapping_until_ms IS NOT NULL OR ended_mapping_until_ms IS NOT NULL);
