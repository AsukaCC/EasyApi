-- Both sync and stream reservations require an explicit HTTP mode.
DROP TRIGGER message_call_price_insert;
CREATE TRIGGER message_call_price_insert BEFORE INSERT ON message_calls
WHEN (NEW.price_version IS 'images-count-v1' AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.image_endpoint IS NULL OR NEW.image_quote IS NULL
     OR NEW.responses_http_stream IS NULL OR NEW.state<>'sending' OR NEW.image_output IS NOT NULL))
 OR (NEW.price_version IS NOT 'images-count-v1' AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;
