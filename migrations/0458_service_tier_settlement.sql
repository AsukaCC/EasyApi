-- Keep the immutable outbound tier and reservation intact for recovery.
ALTER TABLE message_calls ADD COLUMN observed_service_tier TEXT
 CHECK (observed_service_tier IS NULL OR observed_service_tier IN ('auto','default','scale','priority','ultrafast','flex'));
ALTER TABLE message_calls ADD COLUMN settled_service_tier TEXT
 CHECK (settled_service_tier IS NULL OR (settled_service_tier=observed_service_tier AND observed_service_tier IS NOT NULL AND state IN ('metered','settled')));
ALTER TABLE message_calls ADD COLUMN tier_price_quote TEXT
 CHECK ((tier_price_quote IS NULL AND settled_service_tier IS NULL) OR
        (tier_price_quote IS NOT NULL AND settled_service_tier IS NOT NULL AND json_valid(tier_price_quote) AND json_type(tier_price_quote)='object'));
CREATE TRIGGER message_call_tier_evidence BEFORE UPDATE OF observed_service_tier, settled_service_tier, tier_price_quote ON message_calls
WHEN NOT (OLD.state='sending' AND NEW.state='metered') AND
 (NEW.observed_service_tier IS NOT OLD.observed_service_tier OR NEW.settled_service_tier IS NOT OLD.settled_service_tier OR NEW.tier_price_quote IS NOT OLD.tier_price_quote)
BEGIN
 SELECT RAISE(ABORT,'service tier evidence is immutable after metering');
END;
