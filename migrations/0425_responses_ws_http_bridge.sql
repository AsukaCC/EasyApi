-- Preserve the client transport when a WebSocket turn uses a streaming HTTP upstream.
-- Existing WS rows retain their NULL stream flag and continue to be classified as ws_v2.
ALTER TABLE message_calls ADD COLUMN responses_ws_bridge INTEGER NOT NULL DEFAULT 0
    CHECK (responses_ws_bridge=0 OR (responses_ws_bridge=1 AND responses_http_stream IS 1
      AND tariff='responses-mini-v1' AND (chat_platform IS NULL OR chat_platform='grok')
      AND chat_upstream IS NULL AND responses_upstream IS NULL AND provider_messages=0
      AND compact_suffix IS NULL AND compact_inbound=0 AND image_endpoint IS NULL
      AND gemini_upstream IS NULL AND fingerprint_request_id IS NULL AND voice_meter IS NULL
      AND video_meter IS NULL AND grok_search_endpoint IS NULL));
ALTER TABLE message_calls ADD COLUMN ws_compaction INTEGER NOT NULL DEFAULT 0
    CHECK (ws_compaction=0 OR (ws_compaction=1 AND tariff='responses-mini-v1'
      AND (responses_http_stream IS NULL OR responses_ws_bridge=1)
      AND native_compaction_v2=0 AND chat_platform IS NULL AND provider_messages=0
      AND chat_upstream IS NULL AND responses_upstream IS NULL AND compact_suffix IS NULL
      AND fingerprint_request_id IS NULL AND image_endpoint IS NULL AND voice_meter IS NULL
      AND video_meter IS NULL AND gemini_upstream IS NULL AND grok_search_endpoint IS NULL));
CREATE TRIGGER message_call_ws_bridge_identity BEFORE UPDATE OF responses_ws_bridge,ws_compaction ON message_calls
WHEN NEW.responses_ws_bridge<>OLD.responses_ws_bridge OR NEW.ws_compaction<>OLD.ws_compaction
BEGIN SELECT RAISE(ABORT,'WebSocket ingress transport changed'); END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(fingerprint_request_id,json_extract(voice_meter,'$.request_id'),(CASE price_version WHEN 'grok-web-search-v1' THEN 'web_search:' ELSE 'client:' END)||id) AS public_request_id,
    coalesce(embedding_image_input,json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 'test' WHEN responses_ws_bridge=1 THEN 'ws_v2' WHEN gemini_stream=1 OR anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 6 WHEN responses_ws_bridge=1 THEN 3 WHEN gemini_stream=1 OR anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (gemini_stream=1 OR anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    (native_compaction_v2 OR ws_compaction) AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN gemini_image_count>0 AND json_type(gemini_image_quote,'$.unit')='object' THEN coalesce(json_extract(gemini_image_quote,'$.unit.billing_mode'),'image')
         WHEN gemini_action IS NOT NULL AND json_type(coalesce(response_price_quote,group_text_quote),'$.per_request')='object'
              THEN coalesce(json_extract(coalesce(response_price_quote,group_text_quote),'$.per_request.media_mode'),'per_request')
         WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.billing_mode') WHEN video_meter IS NOT NULL THEN 'video' WHEN image_output IS NOT NULL THEN coalesce(json_extract(image_output,'$.billing_mode'),'image') WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN gemini_upstream IS NOT NULL THEN '/v1beta/models' WHEN fingerprint_request_id IS NOT NULL THEN '/admin/accounts/:id/model-fingerprint' WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.endpoint') WHEN grok_search_endpoint IS NOT NULL THEN grok_search_endpoint WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='typesafe-jev-v1' THEN '/v1/systemone' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN gemini_upstream IS NOT NULL THEN gemini_upstream WHEN fingerprint_request_id IS NOT NULL THEN fingerprint_endpoint WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='typesafe-jev-v1' THEN '/v1/systemone' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
