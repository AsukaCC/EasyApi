-- NULL and zero describe every historical receipt. Price is immutable for the attempted call.
ALTER TABLE message_calls ADD COLUMN grok_search_price_per_1k TEXT
    CHECK (grok_search_price_per_1k IS NULL OR chat_platform IS 'grok');
ALTER TABLE message_calls ADD COLUMN grok_search_count INTEGER NOT NULL DEFAULT 0
    CHECK (grok_search_count >= 0 AND (grok_search_count = 0 OR
        (chat_platform IS 'grok' AND grok_search_price_per_1k IS NOT NULL)));

CREATE TRIGGER message_call_grok_search_price_identity BEFORE UPDATE OF grok_search_price_per_1k ON message_calls
WHEN NEW.grok_search_price_per_1k IS NOT OLD.grok_search_price_per_1k
BEGIN
    SELECT RAISE(ABORT,'Grok search price is immutable');
END;

CREATE TRIGGER message_call_grok_search_meter BEFORE UPDATE OF grok_search_count ON message_calls
WHEN NEW.grok_search_count <> OLD.grok_search_count AND NOT (OLD.state='sending' AND NEW.state='metered')
BEGIN
    SELECT RAISE(ABORT,'Grok search count requires a terminal meter');
END;
