-- Keep the existing price snapshot bytes and wallet fingerprint on HTTP receipts.
ALTER TABLE message_calls ADD COLUMN next_responses_image_quote TEXT
    CHECK(next_responses_image_quote IS NULL OR (json_valid(next_responses_image_quote)
          AND tariff='responses-mini-v1' AND image_endpoint IS NULL
          AND chat_platform IS NULL
          AND chat_upstream IS NULL AND responses_upstream IS NULL AND provider_messages=0
          AND compact_inbound=0 AND native_compaction_v2=0));

UPDATE message_calls SET next_responses_image_quote=responses_image_quote WHERE responses_image_quote IS NOT NULL;
DROP TRIGGER message_call_responses_image_identity;
DROP TRIGGER message_call_responses_image_insert;
DROP TRIGGER message_call_image_output;
ALTER TABLE message_calls DROP COLUMN responses_image_quote;
ALTER TABLE message_calls RENAME COLUMN next_responses_image_quote TO responses_image_quote;

CREATE TRIGGER message_call_responses_image_insert BEFORE INSERT ON message_calls
WHEN NEW.responses_image_quote IS NOT NULL AND (NEW.state<>'sending' OR NEW.image_output IS NOT NULL
     OR NOT EXISTS (SELECT 1 FROM responses_text_price_models WHERE version=coalesce(NEW.price_version,'')))
BEGIN SELECT RAISE(ABORT,'invalid Responses image reservation'); END;
CREATE TRIGGER message_call_responses_image_identity BEFORE UPDATE OF responses_image_quote ON message_calls
WHEN OLD.responses_image_quote IS NOT NEW.responses_image_quote
BEGIN SELECT RAISE(ABORT,'immutable Responses image reservation'); END;
CREATE TRIGGER message_call_image_output BEFORE UPDATE OF state,image_output,generated_image_tokens ON message_calls
WHEN ((NEW.image_output IS NOT OLD.image_output OR NEW.generated_image_tokens<>OLD.generated_image_tokens)
       AND NOT ((OLD.image_endpoint IS NOT NULL OR OLD.responses_image_quote IS NOT NULL)
                AND OLD.state='sending' AND NEW.state='metered'))
 OR (NEW.image_endpoint IS NOT NULL AND NEW.state<>'sending' AND NEW.image_output IS NULL)
BEGIN SELECT RAISE(ABORT,'invalid Images meter transition'); END;
