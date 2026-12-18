-- OpenAI is represented by the existing NULL chat_platform on HTTP receipts.
DROP VIEW native_usage_history;
DROP TRIGGER provider_messages_identity;
ALTER TABLE message_calls RENAME COLUMN provider_messages TO prior_provider_messages;
ALTER TABLE message_calls ADD COLUMN provider_messages INTEGER NOT NULL DEFAULT 0
    CHECK (provider_messages IN (0,1) AND (provider_messages=0 OR
        (responses_http_stream IS NOT NULL AND chat_upstream IS NULL AND compact_suffix IS NULL
         AND native_compaction_v2=0 AND tariff<>'messages-v1'
         AND ((chat_platform IS NULL AND (responses_upstream IS NULL OR responses_upstream='/v1/chat/completions'))
              OR (chat_platform IS NOT NULL AND chat_platform IN ('kimi','zhipu','minimax','deepseek','opencode_go')
                  AND (responses_upstream IS NULL OR responses_upstream IN ('/v1/messages','/v1/chat/completions')))))));
UPDATE message_calls SET provider_messages=1 WHERE prior_provider_messages=1;
ALTER TABLE message_calls DROP COLUMN prior_provider_messages;
CREATE TRIGGER provider_messages_identity BEFORE UPDATE OF provider_messages ON message_calls
    WHEN NEW.provider_messages <> OLD.provider_messages
    BEGIN SELECT RAISE(ABORT,'immutable Messages ingress'); END;

CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,(m.subscription_id IS NOT NULL) AS billing_type,CASE WHEN json_type(coalesce(response_price_quote, group_text_quote, haiku_text_quote),'$.per_request')='object' THEN coalesce(json_extract(coalesce(response_price_quote, haiku_text_quote),'$.per_request.media_mode'),'per_request') ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN provider_messages=1 THEN '/v1/messages' WHEN chat_upstream IS NOT NULL THEN '/v1/chat/completions' WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN chat_upstream IS NOT NULL THEN chat_upstream WHEN responses_upstream IS NOT NULL THEN responses_upstream WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
