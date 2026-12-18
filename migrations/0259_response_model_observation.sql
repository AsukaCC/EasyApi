-- A legacy receipt has a NULL conflict marker and uses response_model for its meter identity.
ALTER TABLE message_calls ADD COLUMN metered_response_model TEXT;
ALTER TABLE message_calls ADD COLUMN response_model_conflict INTEGER
    CHECK (response_model_conflict IS NULL OR (state IN ('metered','settled') AND response_model_conflict IN (0,1)));
ALTER TABLE message_calls ADD COLUMN response_model_mismatch INTEGER
    CHECK (response_model_conflict IS NOT NULL OR (metered_response_model IS NULL AND response_model_mismatch IS NULL))
    CHECK (response_model_conflict IS NULL OR
        ((response_model IS NULL AND response_model_mismatch IS NULL) OR
         (response_model IS NOT NULL AND response_model_mismatch IS NOT NULL AND response_model_mismatch IN (0,1))));
CREATE TRIGGER message_call_observation_identity
BEFORE UPDATE OF metered_response_model,response_model_conflict,response_model_mismatch,response_model ON message_calls
WHEN (OLD.response_model_conflict IS NOT NULL OR NEW.response_model_conflict IS NOT NULL)
    AND NOT (OLD.state='sending' AND NEW.state='metered')
    AND (NEW.response_model_conflict IS NOT OLD.response_model_conflict
        OR NEW.metered_response_model IS NOT OLD.metered_response_model
        OR NEW.response_model_mismatch IS NOT OLD.response_model_mismatch
        OR NEW.response_model IS NOT OLD.response_model)
BEGIN
    SELECT RAISE(ABORT,'response model observation is immutable');
END;
