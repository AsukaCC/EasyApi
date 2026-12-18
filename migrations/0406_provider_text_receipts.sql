-- Allow HTTP provider models outside the fixed tariff table to carry a frozen token or per-request quote.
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
      OR NEW.state<>'sending' OR NEW.responses_http_stream IS NOT 0 OR NOT (
          (json_extract(NEW.voice_quote,'$.mode') IS 'realtime' AND length(NEW.model)>0
           AND coalesce(json_extract(NEW.voice_quote,'$.endpoint'),'') IN ('/realtime','/v1/realtime'))
          OR (NEW.model IN ('tts','stt') AND json_extract(NEW.voice_quote,'$.mode') IS NEW.model))
      OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.group_text_quote IS NOT NULL
      OR NEW.chat_upstream IS NOT NULL OR NEW.compact_suffix IS NOT NULL OR NEW.provider_messages<>0))
 OR (NEW.price_version IS 'gemini-count-v1' AND (NEW.tariff<>'responses-mini-v1'
     OR NEW.state<>'sending' OR NEW.responses_http_stream IS NOT 0 OR NEW.gemini_upstream IS NULL
     OR coalesce(NEW.chat_platform,'') NOT IN ('gemini','antigravity') OR NEW.gemini_image_output<>0
     OR coalesce(NEW.group_text_quote,NEW.responses_catalog_quote) IS NULL
     OR NEW.image_endpoint IS NOT NULL OR NEW.chat_upstream IS NOT NULL OR NEW.responses_upstream IS NOT NULL
     OR NEW.compact_suffix IS NOT NULL OR NEW.provider_messages<>0 OR NEW.image_quote IS NOT NULL
     OR NEW.fingerprint_request_id IS NOT NULL OR NEW.voice_quote IS NOT NULL OR NEW.responses_service_tier IS NOT NULL))
 OR (NEW.price_version IS 'provider-text-v1' AND
     (NEW.tariff<>'responses-mini-v1' OR NEW.responses_http_stream IS NULL
      OR coalesce(NEW.chat_platform,'') NOT IN ('deepseek','kimi','zhipu','minimax','opencode_go')
      OR length(NEW.model) NOT BETWEEN 1 AND 128 OR NEW.model GLOB '*[^a-zA-Z0-9_./:-]*'
      OR coalesce(NEW.group_text_quote,NEW.responses_catalog_quote) IS NULL
      OR NEW.state<>'sending' OR NEW.compact_suffix IS NOT NULL OR NEW.image_endpoint IS NOT NULL
      OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR NEW.voice_quote IS NOT NULL
      OR NEW.video_meter IS NOT NULL OR NEW.gemini_upstream IS NOT NULL OR NEW.fingerprint_request_id IS NOT NULL))
 OR (coalesce(NEW.price_version,'') NOT IN ('provider-text-v1','gemini-count-v1','grok-voice-v1','images-count-v1','images-v2','videos-v1','embeddings-v1','alpha-search-v1','alpha-search-hosted-v1','grok-web-search-v1','grok-x-search-v1') AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;
