-- Expand the existing Chat protocol constraint without changing any old receipt.
DROP VIEW native_usage_history;
DROP TRIGGER message_call_chat_identity;
DROP TRIGGER message_call_chat_platform_account;
DROP TRIGGER message_call_chat_platform;
ALTER TABLE message_calls RENAME COLUMN chat_platform TO prior_chat_platform;
ALTER TABLE message_calls RENAME COLUMN chat_upstream TO prior_chat_upstream;
ALTER TABLE message_calls ADD COLUMN chat_upstream TEXT CHECK(chat_upstream IS NULL OR (
    chat_upstream IN ('/v1/chat/completions','/v1/responses','/v1/messages') AND responses_http_stream IS NOT NULL
    AND compact_suffix IS NULL AND native_compaction_v2=0 AND tariff<>'messages-v1'));
ALTER TABLE message_calls ADD COLUMN chat_platform TEXT
    CHECK(chat_platform IS NULL OR (chat_upstream IS NOT NULL AND length(chat_platform)>0));
UPDATE message_calls SET chat_upstream=prior_chat_upstream,chat_platform=prior_chat_platform
    WHERE prior_chat_upstream IS NOT NULL;
ALTER TABLE message_calls DROP COLUMN prior_chat_platform;
ALTER TABLE message_calls DROP COLUMN prior_chat_upstream;
CREATE TRIGGER message_call_chat_platform BEFORE UPDATE OF chat_platform ON message_calls
WHEN NEW.chat_platform IS NOT OLD.chat_platform
BEGIN SELECT RAISE(ABORT,'chat platform changed'); END;
CREATE TRIGGER message_call_chat_platform_account BEFORE INSERT ON message_calls
WHEN NEW.chat_platform IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform=NEW.chat_platform)
BEGIN SELECT RAISE(ABORT,'incorrect chat account platform'); END;

CREATE TRIGGER message_call_chat_identity BEFORE UPDATE OF chat_upstream ON message_calls
WHEN NEW.chat_upstream IS NOT OLD.chat_upstream
BEGIN SELECT RAISE(ABORT,'chat transport changed'); END;

ALTER TABLE message_calls ADD COLUMN chat_write_5m INTEGER NOT NULL DEFAULT 0
    CHECK(chat_write_5m BETWEEN 0 AND 4294967295 AND (chat_write_5m=0 OR
        (chat_upstream IS '/v1/messages' AND state<>'sending' AND responses_write>0 AND responses_write_30m+responses_write_12h=0)));
ALTER TABLE message_calls ADD COLUMN chat_write_1h INTEGER NOT NULL DEFAULT 0
    CHECK(chat_write_1h BETWEEN 0 AND 4294967295 AND (chat_write_1h=0 OR
        (chat_upstream IS '/v1/messages' AND state<>'sending' AND responses_write>0 AND responses_write_30m+responses_write_12h=0)));
CREATE TRIGGER message_call_chat_cache_identity BEFORE UPDATE OF chat_write_5m,chat_write_1h ON message_calls
WHEN OLD.state<>'sending' AND (NEW.chat_write_5m<>OLD.chat_write_5m OR NEW.chat_write_1h<>OLD.chat_write_1h)
BEGIN SELECT RAISE(ABORT,'metered Messages cache writes are immutable'); END;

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
    CASE WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';

INSERT INTO responses_text_price_models(model,version) VALUES
    ('minimax-m2.5','minimax-m2.5-text-v1'),
    ('minimax-m2.7','minimax-m2.7-text-v1'),
    ('minimax-m3','minimax-m3-text-v1');
