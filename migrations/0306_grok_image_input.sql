-- Subsets of existing input and cache buckets. Historical text receipts retain zero.
ALTER TABLE message_calls ADD COLUMN image_input_tokens INTEGER NOT NULL DEFAULT 0
    CHECK (image_input_tokens BETWEEN 0 AND 4294967295 AND
        (image_input_tokens = 0 OR (chat_platform IS 'grok' AND input_tokens IS NOT NULL AND
         image_input_tokens <= input_tokens + cached_input + responses_write)));
ALTER TABLE message_calls ADD COLUMN image_cached_tokens INTEGER NOT NULL DEFAULT 0
    CHECK (image_cached_tokens BETWEEN 0 AND image_input_tokens AND
        (image_cached_tokens = 0 OR image_cached_tokens <= cached_input));

CREATE TRIGGER message_call_grok_image_meter BEFORE UPDATE OF image_input_tokens,image_cached_tokens ON message_calls
WHEN (NEW.image_input_tokens <> OLD.image_input_tokens OR NEW.image_cached_tokens <> OLD.image_cached_tokens)
    AND NOT (OLD.state='sending' AND NEW.state='metered')
BEGIN
    SELECT RAISE(ABORT,'Grok image input counts require a terminal meter');
END;
