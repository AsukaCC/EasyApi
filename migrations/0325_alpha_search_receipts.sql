-- Standalone search freezes a single per-request price. Older receipts keep their identity.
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
 OR (coalesce(NEW.price_version,'') NOT IN ('images-count-v1','images-v2','videos-v1','embeddings-v1','alpha-search-v1','alpha-search-hosted-v1') AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(embedding_image_input,json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN video_meter IS NOT NULL THEN 'video' WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.billing_mode'),'image') WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
