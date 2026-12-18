-- The frozen token tariff from 0377 also prices synchronous generation.
-- Historical Gemini receipts have no action marker and continue to identify counts.
ALTER TABLE message_calls ADD COLUMN gemini_action TEXT CHECK (
    gemini_action IS NULL OR
    (gemini_action='generateContent' AND gemini_upstream IS NOT NULL AND responses_http_stream IS 0)
);
CREATE TRIGGER message_call_gemini_action_identity BEFORE UPDATE OF gemini_action ON message_calls
WHEN NEW.gemini_action IS NOT OLD.gemini_action
BEGIN SELECT RAISE(ABORT,'Gemini action changed'); END;

ALTER TABLE message_calls ADD COLUMN gemini_image_quote TEXT CHECK (
    (gemini_action IS NULL AND gemini_image_quote IS NULL) OR
    (gemini_action IS NOT NULL AND gemini_image_quote IS NOT NULL AND json_valid(gemini_image_quote)
     AND json_type(gemini_image_quote) IS 'object'));
ALTER TABLE message_calls ADD COLUMN gemini_image_count INTEGER NOT NULL DEFAULT 0 CHECK (
    gemini_image_count BETWEEN 0 AND 4294967295 AND (gemini_image_count=0 OR
    (gemini_action IS NOT NULL AND state IN ('metered','settled') AND response_price_quote IS NULL)));
CREATE TRIGGER message_call_gemini_image_quote_identity BEFORE UPDATE OF gemini_image_quote ON message_calls
WHEN NEW.gemini_image_quote IS NOT OLD.gemini_image_quote
BEGIN SELECT RAISE(ABORT,'Gemini image price changed'); END;
CREATE TRIGGER message_call_gemini_image_count_meter BEFORE UPDATE OF gemini_image_count ON message_calls
WHEN NEW.gemini_image_count<>OLD.gemini_image_count AND (OLD.state<>'sending' OR NEW.state<>'metered')
BEGIN SELECT RAISE(ABORT,'invalid Gemini image count transition'); END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(fingerprint_request_id,json_extract(voice_meter,'$.request_id'),(CASE price_version WHEN 'grok-web-search-v1' THEN 'web_search:' ELSE 'client:' END)||id) AS public_request_id,
    coalesce(embedding_image_input,json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 'test' WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 6 WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN gemini_image_count>0 AND json_type(gemini_image_quote,'$.unit')='object' THEN coalesce(json_extract(gemini_image_quote,'$.unit.billing_mode'),'image')
         WHEN gemini_action IS NOT NULL AND json_type(coalesce(response_price_quote,group_text_quote),'$.per_request')='object'
              THEN coalesce(json_extract(coalesce(response_price_quote,group_text_quote),'$.per_request.media_mode'),'per_request')
         WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.billing_mode') WHEN video_meter IS NOT NULL THEN 'video' WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.billing_mode'),'image') WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN gemini_upstream IS NOT NULL THEN '/v1beta/models' WHEN fingerprint_request_id IS NOT NULL THEN '/admin/accounts/:id/model-fingerprint' WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.endpoint') WHEN grok_search_endpoint IS NOT NULL THEN grok_search_endpoint WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN gemini_upstream IS NOT NULL THEN gemini_upstream WHEN fingerprint_request_id IS NOT NULL THEN fingerprint_endpoint WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
