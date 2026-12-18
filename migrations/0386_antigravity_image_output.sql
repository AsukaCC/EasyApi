-- The native Gemini SDK and Anthropic Messages have distinct receipt identities.
ALTER TABLE message_calls ADD COLUMN antigravity_image_output INTEGER NOT NULL DEFAULT 0
    CHECK (antigravity_image_output BETWEEN 0 AND 4294967295
        AND (antigravity_image_output = 0 OR antigravity_messages = 1));
CREATE TRIGGER message_call_antigravity_image_insert BEFORE INSERT ON message_calls
WHEN NEW.antigravity_image_output <> 0
BEGIN SELECT RAISE(ABORT,'unmeasured Antigravity image output'); END;
CREATE TRIGGER message_call_antigravity_image_meter BEFORE UPDATE OF antigravity_image_output ON message_calls
WHEN NEW.antigravity_image_output <> OLD.antigravity_image_output
    AND (OLD.state <> 'sending' OR NEW.state <> 'metered')
BEGIN SELECT RAISE(ABORT,'invalid Antigravity image meter transition'); END;

DROP VIEW usage_report_rows;
CREATE VIEW usage_report_rows AS
SELECT 0 AS archived, m.id, m.user_id, m.key_id, m.group_id, m.measured_us,
       m.requested_model, m.raw_kind, m.kind, m.raw_stream, m.compaction,
       m.billing_type, m.mode, m.input_tokens, m.output_tokens, m.cache_create,
       m.cache_read, m.base_cost, m.actual_cost, m.duration_ms, m.endpoint,
       (m.fingerprint_request_id IS NOT NULL AND CAST(m.actual_cost AS NUMERIC)=0) AS hide_old_test,
       coalesce(CASE WHEN m.gemini_upstream IS NOT NULL THEN m.chat_platform END,m.fingerprint_platform,(SELECT a.platform FROM upstream_accounts a WHERE a.id=m.account_id)) AS account_platform,
       m.account_id, coalesce(m.video_meter->>'request_id',m.public_request_id) AS request_id,
       CASE WHEN m.fingerprint_upstream_model IS NOT NULL THEN m.requested_model ELSE m.model END AS raw_model,
       coalesce(m.fingerprint_upstream_model,m.model) AS upstream_model,
       m.endpoint AS inbound_path, m.upstream_endpoint AS upstream_path,
       coalesce(m.response_model_mismatch,m.response_model COLLATE NOCASE <> m.model) AS mismatch,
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
