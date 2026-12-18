ALTER TABLE message_calls ADD COLUMN anthropic_stream INTEGER NOT NULL DEFAULT 0
    CHECK (anthropic_stream=0 OR (anthropic_stream=1 AND tariff='messages-v1'));
ALTER TABLE message_calls ADD COLUMN first_token_ms INTEGER CHECK(first_token_ms>=0);
DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 THEN 'stream' WHEN tariff='messages-v1' THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 THEN 2 WHEN tariff='messages-v1' THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR tariff<>'messages-v1') AS raw_stream,0 AS compaction,0 AS billing_type,'token' AS mode,
    haiku_create AS cache_create,cached_input+haiku_read AS cache_read,
    CASE tariff WHEN 'messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint
    FROM message_calls m WHERE state='settled';
