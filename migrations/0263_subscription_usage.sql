-- NULL identifies pre-migration and wallet receipts. Preserve the subscription
-- identity even if the user later buys another subscription for the same group.
ALTER TABLE message_calls ADD COLUMN subscription_id TEXT
    CHECK (subscription_id IS NULL OR (group_id IS NOT NULL AND length(subscription_id)>0));
CREATE TRIGGER message_call_subscription_identity BEFORE UPDATE OF subscription_id ON message_calls
WHEN NEW.subscription_id IS NOT OLD.subscription_id
BEGIN SELECT RAISE(ABORT,'receipt subscription changed'); END;

CREATE TABLE subscription_usage_charges (
    receipt_id TEXT PRIMARY KEY NOT NULL REFERENCES message_calls(id) ON DELETE CASCADE,
    subscription_id TEXT NOT NULL,
    actual_cost TEXT NOT NULL
) STRICT;
CREATE VIEW native_dispatch_occupancy AS
    SELECT id,user_id,account_id,subscription_id FROM message_calls
    WHERE state<>'settled' AND (subscription_id IS NULL OR state='sending');

DROP VIEW native_usage_history;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
