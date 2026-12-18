-- Immutable provider endpoint and deployment billing mode for native count calls.
ALTER TABLE message_calls ADD COLUMN gemini_upstream TEXT CHECK(gemini_upstream IS NULL OR
    (price_version IS 'gemini-count-v1' AND (gemini_upstream='/v1beta/models' OR
     (gemini_upstream='/v1internal:streamGenerateContent' AND chat_platform IS 'antigravity'))));
ALTER TABLE message_calls ADD COLUMN gemini_simple INTEGER NOT NULL DEFAULT 0 CHECK(
    gemini_simple=0 OR (gemini_simple=1 AND gemini_upstream IS NOT NULL AND meter_total=0 AND meter_account=0));
ALTER TABLE message_calls ADD COLUMN gemini_image_output INTEGER NOT NULL DEFAULT 0 CHECK(
    gemini_image_output BETWEEN 0 AND 4294967295 AND (gemini_image_output=0 OR gemini_upstream IS NOT NULL));
CREATE TRIGGER message_call_gemini_identity BEFORE UPDATE OF gemini_upstream,gemini_simple ON message_calls
WHEN NEW.gemini_upstream IS NOT OLD.gemini_upstream OR NEW.gemini_simple<>OLD.gemini_simple
BEGIN SELECT RAISE(ABORT,'Gemini receipt identity is immutable'); END;
CREATE TRIGGER message_call_gemini_meter BEFORE UPDATE OF gemini_image_output ON message_calls
WHEN NEW.gemini_image_output<>OLD.gemini_image_output AND (OLD.state<>'sending' OR NEW.state<>'metered')
BEGIN SELECT RAISE(ABORT,'invalid Gemini image meter transition'); END;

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
 OR (coalesce(NEW.price_version,'') NOT IN ('gemini-count-v1','grok-voice-v1','images-count-v1','images-v2','videos-v1','embeddings-v1','alpha-search-v1','alpha-search-hosted-v1','grok-web-search-v1','grok-x-search-v1') AND
    (NEW.image_endpoint IS NOT NULL OR NEW.image_quote IS NOT NULL OR NEW.image_output IS NOT NULL OR
     (NEW.tariff='responses-mini-v1' AND NOT EXISTS (
       SELECT 1 FROM responses_text_price_models WHERE model=coalesce(NEW.billing_model,NEW.model)
       AND version=coalesce(NEW.price_version,'')))))
BEGIN SELECT RAISE(ABORT,'unknown receipt price or invalid Images reservation'); END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    coalesce(fingerprint_request_id,json_extract(voice_meter,'$.request_id'),(CASE price_version WHEN 'grok-web-search-v1' THEN 'web_search:' ELSE 'client:' END)||id) AS public_request_id,
    coalesce(embedding_image_input,json_extract(image_output,'$.image_input_tokens'),image_input_tokens) AS effective_image_input,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 'test' WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN 6 WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.billing_mode') WHEN video_meter IS NOT NULL THEN 'video' WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.billing_mode'),'image') WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN gemini_upstream IS NOT NULL THEN '/v1beta/models' WHEN fingerprint_request_id IS NOT NULL THEN '/admin/accounts/:id/model-fingerprint' WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.endpoint') WHEN grok_search_endpoint IS NOT NULL THEN grok_search_endpoint WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN gemini_upstream IS NOT NULL THEN gemini_upstream WHEN fingerprint_request_id IS NOT NULL THEN fingerprint_endpoint WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
DROP VIEW usage_report_rows;
CREATE VIEW usage_report_rows AS
SELECT 0 AS archived, m.id, m.user_id, m.key_id, m.group_id, m.measured_us,
       m.requested_model, m.raw_kind, m.kind, m.raw_stream, m.compaction,
       m.billing_type, m.mode, m.input_tokens, m.output_tokens, m.cache_create,
       m.cache_read, m.base_cost, m.actual_cost, m.duration_ms, m.endpoint,
       (m.fingerprint_request_id IS NOT NULL AND CAST(m.actual_cost AS NUMERIC)=0) AS hide_old_test,
       coalesce(CASE WHEN m.gemini_upstream IS NOT NULL THEN m.chat_platform END,m.fingerprint_platform,(SELECT a.platform FROM upstream_accounts a WHERE a.id=m.account_id)) AS account_platform,
       m.account_id, coalesce(m.video_meter->>'request_id',m.public_request_id) AS request_id,
       CASE WHEN m.fingerprint_upstream_model IS NOT NULL THEN m.requested_model ELSE m.model END AS raw_model,
       coalesce(m.fingerprint_upstream_model,m.model) AS upstream_model,
       m.endpoint AS inbound_path, m.upstream_endpoint AS upstream_path,
       coalesce(m.response_model_mismatch,m.response_model COLLATE NOCASE <> m.model) AS mismatch,
       m.account_stats_cost AS account_base, CAST(m.account_rate_e4 AS TEXT) AS rate,
       m.effective_image_input + m.generated_image_tokens + m.gemini_image_output AS image_tokens
FROM visible_native_usage_history m
UNION ALL
SELECT 1, id, user_id, key_id, group_id, measured_us,
       requested_model, raw_kind, kind, raw_stream, compaction,
       billing_type, mode, input_tokens, output_tokens, cache_create,
       cache_read, base_cost, actual_cost, duration_ms, endpoint, hide_old_test,
       source_account_platform, doc->>'account_id', doc->>'request_id',
       raw_model, coalesce(nullif(trim(upstream_model),''),raw_model),
       doc->>'inbound_endpoint', admin_doc->>'upstream_endpoint', admin_doc->>'upstream_model_mismatch',
       nullif(admin_doc->'account_stats_cost','null'), coalesce(nullif(admin_doc->'account_rate_multiplier','null'),'1'),
       coalesce(doc->>'image_input_tokens',0) + coalesce(doc->>'image_output_tokens',0)
FROM legacy_usage_history;
