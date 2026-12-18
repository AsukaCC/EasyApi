-- Stage the two linked flags together so simple-mode provider receipts retain their billing policy.
ALTER TABLE message_calls ADD COLUMN next_provider_messages INTEGER NOT NULL DEFAULT 0
    CHECK (next_provider_messages IN (0,1) AND (next_provider_messages=0 OR
        (responses_http_stream IS NOT NULL AND chat_upstream IS NULL AND compact_suffix IS NULL
         AND native_compaction_v2=0 AND tariff<>'messages-v1'
         AND ((chat_platform IS NULL AND (responses_upstream IS NULL OR responses_upstream='/v1/chat/completions'))
              OR (chat_platform IS 'grok' AND (responses_upstream IS NULL OR responses_upstream='/v1/chat/completions'))
              OR (chat_platform IS NOT NULL AND chat_platform IN ('kimi','zhipu','minimax','deepseek','opencode_go')
                  AND (responses_upstream IS NULL OR responses_upstream IN ('/v1/messages','/v1/chat/completions')))))));
ALTER TABLE message_calls ADD COLUMN next_messages_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    next_messages_simple=0 OR (next_messages_simple=1 AND (tariff='messages-v1' OR next_provider_messages=1)
        AND fingerprint_request_id IS NULL AND gemini_simple=0 AND media_simple=0
        AND subscription_id IS NULL AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);

UPDATE message_calls SET next_provider_messages=provider_messages,next_messages_simple=messages_simple
WHERE provider_messages=1 OR messages_simple=1;

DROP TRIGGER message_call_price_insert;
DROP TRIGGER provider_messages_identity;
DROP TRIGGER message_call_messages_billing_mode;
DROP VIEW pending_wallet_estimates;
DROP VIEW native_usage_history;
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
     OR NEW.chat_upstream IS NOT NULL OR NEW.responses_upstream IS NOT NULL OR NEW.next_provider_messages<>0
     OR NEW.compact_suffix IS NOT NULL OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL
     OR NEW.image_output IS NOT NULL OR coalesce(NEW.group_text_quote,NEW.responses_catalog_quote) IS NULL))
 OR (NEW.price_version IN ('alpha-search-v1','alpha-search-hosted-v1') AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.responses_http_stream IS NOT 0 OR NEW.state<>'sending'
     OR NEW.group_id IS NULL OR json_type(NEW.group_text_quote,'$.per_request') IS NOT 'object'
     OR NEW.chat_platform IS NOT NULL OR NEW.responses_upstream IS NOT NULL OR NEW.chat_upstream IS NOT NULL
     OR NEW.compact_suffix IS NOT NULL OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL
     OR NEW.next_provider_messages<>0 OR NEW.native_compaction_v2<>0 OR NEW.responses_service_tier IS NOT NULL))
 OR (NEW.price_version IN ('grok-web-search-v1','grok-x-search-v1') AND
    (NEW.tariff<>'responses-mini-v1' OR NEW.responses_http_stream IS NOT 0 OR NEW.state<>'sending'
     OR NEW.group_id IS NULL OR NEW.chat_platform IS NOT 'grok' OR NEW.grok_search_price_per_1k IS NULL
     OR NEW.grok_search_endpoint IS NULL OR (CASE WHEN NEW.price_version='grok-web-search-v1' THEN
     NEW.grok_search_endpoint NOT IN ('/web_search','/v1/web_search') ELSE NEW.grok_search_endpoint NOT IN ('/x_search','/v1/x_search') END)
     OR NEW.model IS NOT (CASE NEW.price_version WHEN 'grok-web-search-v1' THEN 'grok-web-search' ELSE 'grok-x-search' END)
     OR NEW.explicit_id<>1 OR json_type(NEW.group_text_quote) IS NOT 'object'
     OR NEW.chat_upstream IS NOT NULL OR NEW.responses_upstream IS NOT NULL OR NEW.image_endpoint IS NOT NULL
     OR NEW.compact_suffix IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL
     OR NEW.native_compaction_v2<>0 OR NEW.next_provider_messages<>0 OR NEW.responses_service_tier IS NOT NULL))
 OR (NEW.price_version IS 'grok-voice-v1' AND
     (NEW.tariff<>'responses-mini-v1' OR NEW.voice_quote IS NULL OR NEW.voice_meter IS NOT NULL
      OR NEW.chat_platform IS NOT 'grok' OR NEW.group_id IS NULL OR NEW.explicit_id<>1
      OR NEW.state<>'sending' OR NEW.responses_http_stream IS NOT 0 OR NOT (
          (json_extract(NEW.voice_quote,'$.mode') IS 'realtime' AND length(NEW.model)>0
           AND coalesce(json_extract(NEW.voice_quote,'$.endpoint'),'') IN ('/realtime','/v1/realtime'))
          OR (NEW.model IN ('tts','stt') AND json_extract(NEW.voice_quote,'$.mode') IS NEW.model))
      OR NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.group_text_quote IS NOT NULL
      OR NEW.chat_upstream IS NOT NULL OR NEW.compact_suffix IS NOT NULL OR NEW.next_provider_messages<>0))
 OR (NEW.price_version IS 'gemini-count-v1' AND (NEW.tariff<>'responses-mini-v1'
     OR NEW.state<>'sending' OR NEW.responses_http_stream IS NOT 0 OR NEW.gemini_upstream IS NULL
     OR coalesce(NEW.chat_platform,'') NOT IN ('gemini','antigravity') OR NEW.gemini_image_output<>0
     OR coalesce(NEW.group_text_quote,NEW.responses_catalog_quote) IS NULL
     OR NEW.image_endpoint IS NOT NULL OR NEW.chat_upstream IS NOT NULL OR NEW.responses_upstream IS NOT NULL
     OR NEW.compact_suffix IS NOT NULL OR NEW.next_provider_messages<>0 OR NEW.image_quote IS NOT NULL
     OR NEW.fingerprint_request_id IS NOT NULL OR NEW.voice_quote IS NOT NULL OR NEW.responses_service_tier IS NOT NULL))
 OR (coalesce(NEW.price_version,'') NOT IN ('gemini-count-v1','grok-voice-v1','images-count-v1','images-v2','videos-v1','embeddings-v1','alpha-search-v1','alpha-search-hosted-v1','grok-web-search-v1','grok-x-search-v1') AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;

CREATE TRIGGER provider_messages_identity BEFORE UPDATE OF next_provider_messages ON message_calls
    WHEN NEW.next_provider_messages <> OLD.next_provider_messages
    BEGIN SELECT RAISE(ABORT,'immutable Messages ingress'); END;

CREATE TRIGGER message_call_messages_billing_mode BEFORE UPDATE OF next_messages_simple,meter_windows ON message_calls
WHEN NEW.next_messages_simple<>OLD.next_messages_simple OR (OLD.next_messages_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Messages billing policy is immutable'); END;

CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND next_messages_simple=0 AND gemini_simple=0 AND media_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();

CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(fingerprint_request_id,json_extract(voice_meter,'$.request_id'),(CASE price_version WHEN 'grok-web-search-v1' THEN 'web_search:' ELSE 'client:' END)||id) AS public_request_id,
    coalesce(embedding_image_input,json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 'test' WHEN gemini_stream=1 OR anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 6 WHEN gemini_stream=1 OR anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (gemini_stream=1 OR anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN gemini_image_count>0 AND json_type(gemini_image_quote,'$.unit')='object' THEN coalesce(json_extract(gemini_image_quote,'$.unit.billing_mode'),'image')
         WHEN gemini_action IS NOT NULL AND json_type(coalesce(response_price_quote,group_text_quote),'$.per_request')='object'
              THEN coalesce(json_extract(coalesce(response_price_quote,group_text_quote),'$.per_request.media_mode'),'per_request')
         WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.billing_mode') WHEN video_meter IS NOT NULL THEN 'video' WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.billing_mode'),'image') WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN gemini_upstream IS NOT NULL THEN '/v1beta/models' WHEN fingerprint_request_id IS NOT NULL THEN '/admin/accounts/:id/model-fingerprint' WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.endpoint') WHEN grok_search_endpoint IS NOT NULL THEN grok_search_endpoint WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='typesafe-jev-v1' THEN '/v1/systemone' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN next_provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN gemini_upstream IS NOT NULL THEN gemini_upstream WHEN fingerprint_request_id IS NOT NULL THEN fingerprint_endpoint WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='typesafe-jev-v1' THEN '/v1/systemone' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';

ALTER TABLE message_calls DROP COLUMN messages_simple;
ALTER TABLE message_calls DROP COLUMN provider_messages;
ALTER TABLE message_calls RENAME COLUMN next_provider_messages TO provider_messages;
ALTER TABLE message_calls RENAME COLUMN next_messages_simple TO messages_simple;
