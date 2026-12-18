-- Native Responses prices use the service_tier in the accepted outgoing body.
-- Version 1 tier coefficients are paired with the frozen model tariff.
ALTER TABLE message_calls ADD COLUMN responses_service_tier TEXT
    CHECK (responses_service_tier IS NULL OR (tariff='responses-mini-v1'
        AND responses_service_tier IN ('auto','default','scale','priority','ultrafast','flex')));
CREATE TRIGGER message_call_service_tier_identity BEFORE UPDATE OF responses_service_tier ON message_calls
WHEN NEW.responses_service_tier IS NOT OLD.responses_service_tier
BEGIN
    SELECT RAISE(ABORT,'message call service tier is immutable');
END;
