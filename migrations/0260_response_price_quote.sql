-- A non-null snapshot records adoption of the audited response model.
ALTER TABLE message_calls ADD COLUMN response_price_quote TEXT
    CHECK (response_price_quote IS NULL OR
        (channel_id IS NOT NULL AND response_model IS NOT NULL AND response_model_conflict IS 0
         AND state IN ('metered','settled') AND json_valid(response_price_quote)
         AND json_type(response_price_quote)='object'
         AND coalesce(haiku_text_quote,group_text_quote,responses_catalog_quote) IS NOT NULL));
CREATE TRIGGER message_call_response_price_identity BEFORE UPDATE OF response_price_quote ON message_calls
WHEN NEW.response_price_quote IS NOT OLD.response_price_quote AND NOT (OLD.state='sending' AND NEW.state='metered')
BEGIN
    SELECT RAISE(ABORT,'response price is immutable after metering');
END;

DROP VIEW native_usage_history;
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
