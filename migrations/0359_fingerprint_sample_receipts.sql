-- A sample is billed once for the job and turn, independently of its validity for scoring.
ALTER TABLE message_calls ADD COLUMN fingerprint_request_id TEXT;
ALTER TABLE message_calls ADD COLUMN fingerprint_endpoint TEXT;
CREATE UNIQUE INDEX fingerprint_sample_identity ON message_calls(fingerprint_request_id)
WHERE fingerprint_request_id IS NOT NULL;
DROP VIEW personal_usage_history;
DROP VIEW usage_report_rows;
DROP VIEW visible_native_usage_history;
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
    CASE WHEN fingerprint_request_id IS NOT NULL THEN '/admin/accounts/:id/model-fingerprint' WHEN voice_meter IS NOT NULL THEN json_extract(voice_quote,'$.endpoint') WHEN grok_search_endpoint IS NOT NULL THEN grok_search_endpoint WHEN price_version IN ('alpha-search-v1','alpha-search-hosted-v1') THEN '/v1/alpha/search' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN image_endpoint WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN fingerprint_request_id IS NOT NULL THEN fingerprint_endpoint WHEN price_version='alpha-search-v1' THEN '/v1/alpha/search' WHEN price_version='alpha-search-hosted-v1' THEN '/v1/responses' WHEN price_version='embeddings-v1' THEN '/v1/embeddings' WHEN video_meter IS NOT NULL THEN json_extract(video_meter,'$.endpoint') WHEN image_endpoint IS NOT NULL THEN coalesce(json_extract(image_output,'$.upstream_endpoint'),image_endpoint) WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
CREATE VIEW visible_native_usage_history AS SELECT m.* FROM native_usage_history m WHERE NOT EXISTS(SELECT 1 FROM native_usage_removed d WHERE d.id=m.id);
CREATE VIEW usage_report_rows AS
SELECT 0 AS archived, m.id, m.user_id, m.key_id, m.group_id, m.measured_us,
       m.requested_model, m.raw_kind, m.kind, m.raw_stream, m.compaction,
       m.billing_type, m.mode, m.input_tokens, m.output_tokens, m.cache_create,
       m.cache_read, m.base_cost, m.actual_cost, m.duration_ms, m.endpoint,
       (m.fingerprint_request_id IS NOT NULL AND CAST(m.actual_cost AS NUMERIC)=0) AS hide_old_test,
       (SELECT a.platform FROM upstream_accounts a WHERE a.id=m.account_id) AS account_platform,
       m.account_id, coalesce(m.video_meter->>'request_id',m.public_request_id) AS request_id,
       m.model AS raw_model, m.model AS upstream_model,
       m.endpoint AS inbound_path, m.upstream_endpoint AS upstream_path,
       coalesce(m.response_model_mismatch,m.response_model COLLATE NOCASE <> m.model) AS mismatch,
       m.account_stats_cost AS account_base, CAST(m.account_rate_e4 AS TEXT) AS rate,
       m.effective_image_input + m.generated_image_tokens AS image_tokens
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

CREATE VIEW personal_usage_history AS
SELECT archived,id,user_id,key_id,group_id,measured_us,requested_model,raw_kind,kind,raw_stream,
       compaction,billing_type,mode,input_tokens,output_tokens,cache_create,cache_read,base_cost,
       actual_cost,duration_ms,endpoint,hide_old_test,account_platform
FROM usage_report_rows;

DROP VIEW native_dispatch_occupancy;
CREATE VIEW native_dispatch_occupancy AS
    SELECT id,user_id,account_id,subscription_id FROM message_calls
    WHERE state<>'settled' AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000) AND (subscription_id IS NULL OR state='sending')
    UNION ALL
    SELECT id,user_id,account_id,subscription_id FROM grok_video_jobs
    WHERE task_tag IS NULL AND hold_until>unixepoch();
