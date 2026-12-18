-- Existing Responses and catalog receipts retain their price identity.
ALTER TABLE message_calls ADD COLUMN haiku_channel_quote TEXT
    CHECK (haiku_channel_quote IS NULL OR (haiku_cache_version=1 AND channel_id IS NOT NULL
        AND group_id IS NOT NULL AND json_valid(haiku_channel_quote) AND json_type(haiku_channel_quote)='object'));

CREATE TRIGGER message_call_haiku_quote_identity BEFORE UPDATE OF haiku_channel_quote ON message_calls
WHEN NEW.haiku_channel_quote IS NOT OLD.haiku_channel_quote
BEGIN
    SELECT RAISE(ABORT,'admitted Haiku price is immutable');
END;

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,0 AS billing_type,CASE WHEN json_type(coalesce(group_text_quote, haiku_channel_quote),'$.per_request')='object' THEN 'per_request' ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
