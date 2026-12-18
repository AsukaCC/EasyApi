-- All native receipts before this migration came from the Messages text gateway.
ALTER TABLE message_calls ADD COLUMN tariff TEXT NOT NULL DEFAULT 'messages-v1'
    CHECK(tariff IN ('messages-v1','responses-mini-v1'));
ALTER TABLE message_calls ADD COLUMN cached_input INTEGER NOT NULL DEFAULT 0
    CHECK(cached_input>=0 AND (cached_input=0 OR (tariff='responses-mini-v1' AND state<>'sending')));
DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE tariff WHEN 'messages-v1' THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE tariff WHEN 'messages-v1' THEN 1 ELSE 3 END AS raw_kind,
    (tariff <> 'messages-v1') AS raw_stream,0 AS compaction,0 AS billing_type,'token' AS mode,
    0 AS cache_create,cached_input AS cache_read,
    CASE tariff WHEN 'messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint
    FROM message_calls m WHERE state='settled';
