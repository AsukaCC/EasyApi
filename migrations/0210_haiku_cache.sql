ALTER TABLE message_calls ADD COLUMN haiku_cache_version INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_cache_version=0 OR (haiku_cache_version=1 AND tariff='messages-v1'));
ALTER TABLE message_calls ADD COLUMN haiku_read INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_read BETWEEN 0 AND 200000 AND (haiku_read=0 OR haiku_cache_version=1));
ALTER TABLE message_calls ADD COLUMN haiku_create INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_create BETWEEN 0 AND 200000 AND (haiku_create=0 OR haiku_cache_version=1));
ALTER TABLE message_calls ADD COLUMN haiku_5m INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_5m BETWEEN 0 AND 200000 AND (haiku_5m=0 OR haiku_cache_version=1));
ALTER TABLE message_calls ADD COLUMN haiku_1h INTEGER NOT NULL DEFAULT 0
    CHECK (haiku_1h BETWEEN 0 AND 200000 AND (haiku_1h=0 OR haiku_cache_version=1));
DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE tariff WHEN 'messages-v1' THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE tariff WHEN 'messages-v1' THEN 1 ELSE 3 END AS raw_kind,
    (tariff <> 'messages-v1') AS raw_stream,0 AS compaction,0 AS billing_type,'token' AS mode,
    haiku_create AS cache_create,cached_input+haiku_read AS cache_read,
    CASE tariff WHEN 'messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint
    FROM message_calls m WHERE state='settled';
