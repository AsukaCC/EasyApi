-- Each archive action has its own generation, so a stale confirmation cannot
-- remove an account that was restored and subsequently archived again.
ALTER TABLE upstream_accounts ADD COLUMN archive_token TEXT;
UPDATE upstream_accounts SET archive_token=lower(hex(randomblob(16))) WHERE deleted_at IS NOT NULL;
CREATE INDEX archived_accounts_by_time ON upstream_accounts(platform,deleted_at DESC,id DESC)
    WHERE deleted_at IS NOT NULL;

-- Receipts keep only the identity and platform needed for historical reports.
-- Operational credentials and settings can then be physically deleted.
CREATE TABLE billing_account_identities (
    id TEXT PRIMARY KEY NOT NULL,
    platform TEXT NOT NULL
) STRICT;
INSERT INTO billing_account_identities(id,platform)
    SELECT id,platform FROM upstream_accounts WHERE id IN (SELECT account_id FROM message_calls);

DROP VIEW personal_usage_history;
DROP VIEW usage_report_rows;
DROP VIEW native_dispatch_occupancy;
DROP TRIGGER record_account_last_use;
DROP TRIGGER message_call_chat_platform_account;
DROP TRIGGER message_call_antigravity_messages_account;
DROP INDEX message_inflight_account;
DROP INDEX message_account_window;

ALTER TABLE message_calls ADD COLUMN receipt_account_id TEXT REFERENCES billing_account_identities(id);
UPDATE message_calls SET receipt_account_id=account_id;
ALTER TABLE message_calls DROP COLUMN account_id;
ALTER TABLE message_calls RENAME COLUMN receipt_account_id TO account_id;

CREATE TRIGGER receipt_account_exists BEFORE INSERT ON message_calls
BEGIN
    SELECT RAISE(ABORT,'missing receipt account')
        WHERE NOT EXISTS (SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id);
    INSERT INTO billing_account_identities(id,platform)
        SELECT id,platform FROM upstream_accounts WHERE id=NEW.account_id
        ON CONFLICT(id) DO NOTHING;
END;
CREATE TRIGGER receipt_account_immutable BEFORE UPDATE OF account_id ON message_calls
WHEN OLD.account_id IS NOT NEW.account_id
BEGIN SELECT RAISE(ABORT,'immutable receipt account'); END;


CREATE INDEX message_inflight_account ON message_calls(account_id) WHERE state<>'settled';

CREATE INDEX message_account_window ON message_calls(account_id,measured_us) WHERE state='settled';

CREATE TRIGGER record_account_last_use AFTER UPDATE OF state ON message_calls
WHEN NEW.state='settled' AND OLD.state<>'settled'
BEGIN
    UPDATE upstream_account_data SET last_used_us=NEW.measured_us WHERE account_id=NEW.account_id
      AND (last_used_us IS NULL OR last_used_us<NEW.measured_us);
END;

CREATE TRIGGER message_call_chat_platform_account BEFORE INSERT ON message_calls
WHEN NEW.chat_platform IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform=NEW.chat_platform)
BEGIN SELECT RAISE(ABORT,'incorrect HTTP account platform'); END;

CREATE TRIGGER message_call_antigravity_messages_account BEFORE INSERT ON message_calls
WHEN NEW.antigravity_messages=1 AND NOT EXISTS (
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform='antigravity'
        AND account_type IN ('upstream','oauth'))
BEGIN SELECT RAISE(ABORT,'incorrect Antigravity Messages account'); END;

CREATE VIEW native_dispatch_occupancy AS
    SELECT id,user_id,account_id,subscription_id FROM message_calls
    WHERE state<>'settled' AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000) AND (subscription_id IS NULL OR state='sending')
    UNION ALL
    SELECT id,user_id,account_id,subscription_id FROM grok_video_jobs
    WHERE task_tag IS NULL AND hold_until>unixepoch();

CREATE VIEW usage_report_rows AS
SELECT 0 AS archived, m.id, m.user_id, m.key_id, m.group_id, m.measured_us,
       m.requested_model, m.raw_kind, m.kind, m.raw_stream, m.compaction,
       m.billing_type, m.mode, m.input_tokens, m.output_tokens, m.cache_create,
       m.cache_read, m.base_cost, m.actual_cost, m.duration_ms, m.endpoint,
       (m.fingerprint_request_id IS NOT NULL AND CAST(m.actual_cost AS NUMERIC)=0) AS hide_old_test,
       coalesce(CASE WHEN m.gemini_upstream IS NOT NULL THEN m.chat_platform END,m.fingerprint_platform,(SELECT a.platform FROM billing_account_identities a WHERE a.id=m.account_id)) AS account_platform,
       m.account_id, coalesce(m.video_meter->>'request_id',m.public_request_id) AS request_id,
       CASE WHEN m.fingerprint_upstream_model IS NOT NULL THEN m.requested_model ELSE coalesce(m.bedrock_upstream_model,m.vertex_upstream_model,m.model) END AS raw_model,
       coalesce(m.fingerprint_upstream_model,m.bedrock_upstream_model,m.vertex_upstream_model,m.model) AS upstream_model,
       m.endpoint AS inbound_path, m.upstream_endpoint AS upstream_path,
       coalesce(m.response_model_mismatch,m.response_model COLLATE NOCASE <> coalesce(m.bedrock_upstream_model,m.vertex_upstream_model,m.model)) AS mismatch,
       m.account_stats_cost AS account_base, CAST(m.account_rate_e4 AS TEXT) AS rate,
       m.effective_image_input + m.generated_image_tokens + m.gemini_image_output + m.antigravity_image_output AS image_tokens
FROM visible_native_usage_history m
UNION ALL
SELECT 1, id, user_id, key_id, group_id, measured_us,
       requested_model, raw_kind, kind, raw_stream, compaction,
       billing_type, mode, input_tokens, output_tokens, cache_create,
       cache_read, base_cost, actual_cost, duration_ms, endpoint, hide_old_test,
       source_account_platform, doc->>'account_id', doc->>'request_id',
       raw_model, coalesce(nullif(trim(upstream_model),''),raw_model),
       doc->>'inbound_endpoint', admin_doc->>'upstream_endpoint', admin_doc->>'upstream_model_mismatch',
       nullif(admin_doc->'account_stats_cost','null'), coalesce(nullif(admin_doc->'account_rate_multiplier','null'),'1'),
       coalesce(doc->>'image_input_tokens',0) + coalesce(doc->>'image_output_tokens',0)
FROM legacy_usage_history;

CREATE VIEW personal_usage_history AS
SELECT archived,id,user_id,key_id,group_id,measured_us,requested_model,raw_kind,kind,raw_stream,
       compaction,billing_type,mode,input_tokens,output_tokens,cache_create,cache_read,base_cost,
       actual_cost,duration_ms,endpoint,hide_old_test,account_platform
FROM usage_report_rows;
