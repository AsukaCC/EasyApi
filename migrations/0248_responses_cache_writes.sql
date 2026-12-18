-- Zero defaults preserve the existing token breakdown and wallet fingerprints.
ALTER TABLE message_calls ADD COLUMN responses_write INTEGER NOT NULL DEFAULT 0
    CHECK(responses_write BETWEEN 0 AND 4294967295 AND (responses_write=0 OR (tariff='responses-mini-v1' AND state<>'sending')));
ALTER TABLE message_calls ADD COLUMN responses_write_30m INTEGER NOT NULL DEFAULT 0
    CHECK(responses_write_30m BETWEEN 0 AND responses_write);
ALTER TABLE message_calls ADD COLUMN responses_write_12h INTEGER NOT NULL DEFAULT 0
    CHECK(responses_write_12h BETWEEN 0 AND responses_write AND
          (responses_write_30m+responses_write_12h IN (0,responses_write)));

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,0 AS billing_type,'token' AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';

CREATE TRIGGER message_call_responses_write_identity
BEFORE UPDATE OF responses_write,responses_write_30m,responses_write_12h ON message_calls
WHEN OLD.state<>'sending' AND (
    NEW.responses_write<>OLD.responses_write OR NEW.responses_write_30m<>OLD.responses_write_30m
    OR NEW.responses_write_12h<>OLD.responses_write_12h
)
BEGIN
    SELECT RAISE(ABORT,'metered Responses cache writes are immutable');
END;
