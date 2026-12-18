-- Prices and request estimates are frozen before the HTTP send. The provider ID
-- and actual character count or duration are known only after a complete response.
ALTER TABLE message_calls ADD COLUMN voice_quote TEXT CHECK(voice_quote IS NULL OR
    (price_version IS 'grok-voice-v1' AND json_type(voice_quote) IS 'object'));
ALTER TABLE message_calls ADD COLUMN voice_meter TEXT CHECK(voice_meter IS NULL OR
    (voice_quote IS NOT NULL AND json_type(voice_meter) IS 'object'
     AND json_type(voice_meter,'$.request_id') IS 'text'
     AND state IN ('metered','settled')));
CREATE TRIGGER message_call_voice_quote BEFORE UPDATE OF voice_quote ON message_calls
WHEN NEW.voice_quote IS NOT OLD.voice_quote
BEGIN SELECT RAISE(ABORT,'immutable voice price'); END;
CREATE TRIGGER message_call_voice_meter BEFORE UPDATE OF voice_meter,state ON message_calls
WHEN NEW.voice_quote IS NOT NULL AND ((NEW.state='sending')<>(NEW.voice_meter IS NULL)
    OR (OLD.voice_meter IS NOT NULL AND NEW.voice_meter IS NOT OLD.voice_meter))
BEGIN SELECT RAISE(ABORT,'invalid voice measurement'); END;

DROP TRIGGER message_call_price_insert;
CREATE TRIGGER message_call_price_insert BEFORE INSERT ON message_calls
WHEN (NEW.price_version IN ('images-count-v1','images-v2') AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.image_endpoint IS NULL OR NEW.image_quote IS NULL
     OR NEW.responses_http_stream IS NULL OR NEW.state<>'sending' OR NEW.image_output IS NOT NULL))
 OR (NEW.price_version IS 'videos-v1' AND
     (NEW.tariff<>'responses-mini-v1' OR NEW.video_meter IS NULL OR NEW.chat_platform IS NOT 'grok'
      OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL
      OR NEW.state<>'metered' OR NEW.responses_http_stream IS NOT 0 OR NEW.explicit_id<>1
      OR NEW.input_tokens IS NOT 0 OR NEW.output_tokens IS NOT 0))
 OR (NEW.price_version IS NOT 'videos-v1' AND NEW.video_meter IS NOT NULL)
 OR (NEW.price_version IS 'embeddings-v1' AND
    (NEW.responses_http_stream IS NOT 0 OR NEW.state<>'sending' OR NEW.chat_platform IS NOT NULL
     OR NEW.chat_upstream IS NOT NULL OR NEW.responses_upstream IS NOT NULL OR NEW.provider_messages<>0
     OR NEW.compact_suffix IS NOT NULL OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL
     OR NEW.image_output IS NOT NULL OR coalesce(NEW.group_text_quote,NEW.responses_catalog_quote) IS NULL))
 OR (NEW.price_version IN ('alpha-search-v1','alpha-search-hosted-v1') AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.responses_http_stream IS NOT 0 OR NEW.state<>'sending'
     OR NEW.group_id IS NULL OR json_type(NEW.group_text_quote,'$.per_request') IS NOT 'object'
     OR NEW.chat_platform IS NOT NULL OR NEW.responses_upstream IS NOT NULL OR NEW.chat_upstream IS NOT NULL
     OR NEW.compact_suffix IS NOT NULL OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL
     OR NEW.provider_messages<>0 OR NEW.native_compaction_v2<>0 OR NEW.responses_service_tier IS NOT NULL))
 OR (NEW.price_version IN ('grok-web-search-v1','grok-x-search-v1') AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.responses_http_stream IS NOT 0 OR NEW.state<>'sending'
     OR NEW.group_id IS NULL OR NEW.chat_platform IS NOT 'grok' OR NEW.grok_search_price_per_1k IS NULL
     OR NEW.grok_search_endpoint IS NULL OR (CASE WHEN NEW.price_version='grok-web-search-v1' THEN
     NEW.grok_search_endpoint NOT IN ('/web_search','/v1/web_search') ELSE NEW.grok_search_endpoint NOT IN ('/x_search','/v1/x_search') END)
     OR NEW.model IS NOT (CASE NEW.price_version WHEN 'grok-web-search-v1' THEN 'grok-web-search' ELSE 'grok-x-search' END)
     OR NEW.explicit_id<>1 OR json_type(NEW.group_text_quote) IS NOT 'object'
     OR NEW.chat_upstream IS NOT NULL OR NEW.responses_upstream IS NOT NULL OR NEW.image_endpoint IS NOT NULL
     OR NEW.compact_suffix IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL
     OR NEW.native_compaction_v2<>0 OR NEW.provider_messages<>0 OR NEW.responses_service_tier IS NOT NULL))
 OR (NEW.price_version IS 'grok-voice-v1' AND
     (NEW.tariff<>'responses-mini-v1' OR NEW.voice_quote IS NULL OR NEW.voice_meter IS NOT NULL
      OR NEW.chat_platform IS NOT 'grok' OR NEW.group_id IS NULL OR NEW.explicit_id<>1
      OR NEW.state<>'sending' OR NEW.responses_http_stream IS NOT 0 OR NEW.model NOT IN ('tts','stt')
      OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.group_text_quote IS NOT NULL
      OR NEW.chat_upstream IS NOT NULL OR NEW.compact_suffix IS NOT NULL OR NEW.provider_messages<>0))
 OR (coalesce(NEW.price_version,'') NOT IN ('grok-voice-v1','images-count-v1','images-v2','videos-v1','embeddings-v1','alpha-search-v1','alpha-search-hosted-v1','grok-web-search-v1','grok-x-search-v1') AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(json_extract(voice_meter,'$.request_id'),(CASE price_version WHEN 'grok-web-search-v1' THEN 'web_search:' ELSE 'client:' END)||id) AS public_request_id,
    coalesce(embedding_image_input,json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.billing_mode') WHEN video_meter IS NOT NULL THEN 'video' WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.billing_mode'),'image') WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.endpoint') WHEN grok_search_endpoint IS NOT NULL THEN grok_search_endpoint WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';

CREATE INDEX legacy_usage_grok_audio_request ON legacy_usage_history(key_id, doc->>'request_id')
WHERE (doc->>'request_id') GLOB 'grok_audio:*';
