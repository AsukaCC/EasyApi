-- Existing calls predate support for native compaction.
ALTER TABLE message_calls ADD COLUMN native_compaction_v2 INTEGER NOT NULL DEFAULT 0
    CHECK (native_compaction_v2=0 OR (native_compaction_v2=1 AND responses_http_stream IS 1));
DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,0 AS billing_type,'token' AS mode,
    haiku_create AS cache_create,cached_input+haiku_read AS cache_read,
    CASE tariff WHEN 'messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint
    FROM message_calls m WHERE state='settled';
