-- Keep the Images reservation in the same concurrency, wallet and recovery
-- queues as other native calls. Previous receipts keep their original version.
ALTER TABLE message_calls ADD COLUMN image_endpoint TEXT
    CHECK(image_endpoint IS NULL OR image_endpoint IN ('/v1/images/generations','/v1/images/edits'));
ALTER TABLE message_calls ADD COLUMN image_quote TEXT CHECK(image_quote IS NULL OR json_valid(image_quote));
ALTER TABLE message_calls ADD COLUMN image_output TEXT CHECK(image_output IS NULL OR json_valid(image_output));
ALTER TABLE message_calls ADD COLUMN generated_image_tokens INTEGER NOT NULL DEFAULT 0
    CHECK(generated_image_tokens>=0 AND (generated_image_tokens=0 OR image_output IS NOT NULL));
DROP TRIGGER message_call_price_insert;
CREATE TRIGGER message_call_price_insert BEFORE INSERT ON message_calls
WHEN (NEW.price_version IS 'images-count-v1' AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.image_endpoint IS NULL OR NEW.image_quote IS NULL
     OR NEW.responses_http_stream IS NOT 0 OR NEW.state<>'sending' OR NEW.image_output IS NOT NULL))
 OR (NEW.price_version IS NOT 'images-count-v1' AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;

CREATE TRIGGER message_call_image_identity BEFORE UPDATE OF image_endpoint,image_quote ON message_calls
WHEN NEW.image_endpoint IS NOT OLD.image_endpoint OR NEW.image_quote IS NOT OLD.image_quote
BEGIN SELECT RAISE(ABORT,'immutable Images reservation'); END;
CREATE TRIGGER message_call_image_output BEFORE UPDATE OF state,image_output,generated_image_tokens ON message_calls
WHEN ((NEW.image_output IS NOT OLD.image_output OR NEW.generated_image_tokens<>OLD.generated_image_tokens)
       AND NOT (OLD.image_endpoint IS NOT NULL AND OLD.state='sending' AND NEW.state='metered'))
 OR (NEW.image_endpoint IS NOT NULL AND NEW.state<>'sending' AND NEW.image_output IS NULL)
BEGIN SELECT RAISE(ABORT,'invalid Images meter transition'); END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN image_endpoint IS NOT NULL THEN 'image' WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
