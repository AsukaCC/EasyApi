-- Preserve all four counters while extending the window to both signed 5.2 models.
DROP VIEW native_usage_history;
ALTER TABLE message_calls RENAME COLUMN haiku_read TO prior_haiku_read;
ALTER TABLE message_calls RENAME COLUMN haiku_create TO prior_haiku_create;
ALTER TABLE message_calls RENAME COLUMN haiku_5m TO prior_haiku_5m;
ALTER TABLE message_calls RENAME COLUMN haiku_1h TO prior_haiku_1h;
ALTER TABLE message_calls ADD COLUMN haiku_read INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_read BETWEEN 0 AND CASE WHEN model IN ('claude-fable-5','claude-fable-5-1','claude-fable-5-2','claude-mythos-5-2') THEN 1048576 ELSE 200000 END
           AND (haiku_read=0 OR haiku_cache_version=1));
ALTER TABLE message_calls ADD COLUMN haiku_create INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_create BETWEEN 0 AND CASE WHEN model IN ('claude-fable-5','claude-fable-5-1','claude-fable-5-2','claude-mythos-5-2') THEN 1048576 ELSE 200000 END
           AND (haiku_create=0 OR haiku_cache_version=1));
ALTER TABLE message_calls ADD COLUMN haiku_5m INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_5m BETWEEN 0 AND CASE WHEN model IN ('claude-fable-5','claude-fable-5-1','claude-fable-5-2','claude-mythos-5-2') THEN 1048576 ELSE 200000 END
           AND (haiku_5m=0 OR haiku_cache_version=1));
ALTER TABLE message_calls ADD COLUMN haiku_1h INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_1h BETWEEN 0 AND CASE WHEN model IN ('claude-fable-5','claude-fable-5-1','claude-fable-5-2','claude-mythos-5-2') THEN 1048576 ELSE 200000 END
           AND (haiku_1h=0 OR haiku_cache_version=1));
UPDATE message_calls SET haiku_read=prior_haiku_read,
    haiku_create=prior_haiku_create,
    haiku_5m=prior_haiku_5m,
    haiku_1h=prior_haiku_1h
WHERE prior_haiku_read<>0 OR prior_haiku_create<>0 OR prior_haiku_5m<>0 OR prior_haiku_1h<>0;
ALTER TABLE message_calls DROP COLUMN prior_haiku_read;
ALTER TABLE message_calls DROP COLUMN prior_haiku_create;
ALTER TABLE message_calls DROP COLUMN prior_haiku_5m;
ALTER TABLE message_calls DROP COLUMN prior_haiku_1h;

CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,0 AS billing_type,CASE WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
