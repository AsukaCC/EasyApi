DROP VIEW native_usage_history;
-- Preserve accepted historical levels and extend the two fields used by native usage.
ALTER TABLE message_calls RENAME COLUMN requested_reasoning_effort TO prior_requested_effort;
ALTER TABLE message_calls RENAME COLUMN reasoning_effort TO prior_effective_effort;
ALTER TABLE message_calls ADD COLUMN requested_reasoning_effort TEXT
    CHECK (requested_reasoning_effort IN ('none','minimal','low','medium','high','xhigh','max','ultra'));
ALTER TABLE message_calls ADD COLUMN reasoning_effort TEXT
    CHECK (reasoning_effort IN ('none','low','medium','high','xhigh','max','ultra'));
UPDATE message_calls SET requested_reasoning_effort=prior_requested_effort,reasoning_effort=prior_effective_effort
    WHERE prior_requested_effort IS NOT NULL OR prior_effective_effort IS NOT NULL;
ALTER TABLE message_calls DROP COLUMN prior_requested_effort;
ALTER TABLE message_calls DROP COLUMN prior_effective_effort;

CREATE TRIGGER message_call_effort_identity BEFORE UPDATE OF requested_reasoning_effort,reasoning_effort ON message_calls
WHEN NEW.requested_reasoning_effort IS NOT OLD.requested_reasoning_effort OR NEW.reasoning_effort IS NOT OLD.reasoning_effort
BEGIN
    SELECT RAISE(ABORT,'admitted reasoning levels are immutable');
END;

CREATE VIEW native_usage_history AS SELECT m.*,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 'stream'
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 'sync' ELSE 'ws_v2' END AS kind,
    CASE WHEN anthropic_stream=1 OR responses_http_stream=1 THEN 2
         WHEN tariff='messages-v1' OR responses_http_stream=0 THEN 1 ELSE 3 END AS raw_kind,
    (anthropic_stream=1 OR (tariff<>'messages-v1' AND coalesce(responses_http_stream,1)=1)) AS raw_stream,
    native_compaction_v2 AS compaction,0 AS billing_type,CASE WHEN json_type(group_text_quote,'$.per_request')='object' THEN 'per_request' ELSE 'token' END AS mode,
    haiku_create+responses_write AS cache_create,cached_input+haiku_read AS cache_read,
    CASE WHEN compact_inbound=1 THEN '/v1/responses/compact'
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS endpoint,
    CASE WHEN compact_suffix IS NOT NULL THEN '/v1/responses'||compact_suffix
         WHEN tariff='messages-v1' THEN '/v1/messages' ELSE '/v1/responses' END AS upstream_endpoint
    FROM message_calls m WHERE state='settled';
