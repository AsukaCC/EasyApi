-- Preserve receipt identity and the original cache counters when widening both protocol checks.
DROP VIEW native_usage_history;
DROP TRIGGER message_call_responses_upstream;
DROP TRIGGER message_call_chat_cache_identity;
ALTER TABLE message_calls RENAME COLUMN responses_upstream TO prior_responses_upstream;
ALTER TABLE message_calls RENAME COLUMN chat_write_5m TO prior_write_5m;
ALTER TABLE message_calls RENAME COLUMN chat_write_1h TO prior_write_1h;
ALTER TABLE message_calls ADD COLUMN responses_upstream TEXT CHECK(responses_upstream IS NULL OR
    (responses_upstream IN ('/v1/chat/completions','/v1/messages') AND chat_upstream IS NULL AND responses_http_stream IS NOT NULL
     AND compact_suffix IS NULL AND native_compaction_v2=0 AND tariff<>'messages-v1'));
ALTER TABLE message_calls ADD COLUMN chat_write_5m INTEGER NOT NULL DEFAULT 0
    CHECK(chat_write_5m BETWEEN 0 AND 4294967295 AND (chat_write_5m=0 OR
        (coalesce(chat_upstream,responses_upstream) IS '/v1/messages' AND state<>'sending' AND responses_write>0 AND responses_write_30m+responses_write_12h=0)));
ALTER TABLE message_calls ADD COLUMN chat_write_1h INTEGER NOT NULL DEFAULT 0
    CHECK(chat_write_1h BETWEEN 0 AND 4294967295 AND (chat_write_1h=0 OR
        (coalesce(chat_upstream,responses_upstream) IS '/v1/messages' AND state<>'sending' AND responses_write>0 AND responses_write_30m+responses_write_12h=0)));
UPDATE message_calls SET responses_upstream=prior_responses_upstream,
    chat_write_5m=prior_write_5m,chat_write_1h=prior_write_1h
    WHERE prior_responses_upstream IS NOT NULL OR prior_write_5m<>0 OR prior_write_1h<>0;
ALTER TABLE message_calls DROP COLUMN prior_write_5m;
ALTER TABLE message_calls DROP COLUMN prior_write_1h;
ALTER TABLE message_calls DROP COLUMN prior_responses_upstream;
CREATE TRIGGER message_call_chat_cache_identity BEFORE UPDATE OF chat_write_5m,chat_write_1h ON message_calls
WHEN OLD.state<>'sending' AND (NEW.chat_write_5m<>OLD.chat_write_5m OR NEW.chat_write_1h<>OLD.chat_write_1h)
BEGIN SELECT RAISE(ABORT,'metered Messages cache writes are immutable'); END;

CREATE TRIGGER message_call_responses_upstream BEFORE UPDATE OF responses_upstream ON message_calls
WHEN NEW.responses_upstream IS NOT OLD.responses_upstream
BEGIN SELECT RAISE(ABORT,'Responses transport changed'); END;
CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
