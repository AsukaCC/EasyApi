-- Persist HTTP Responses billing across a restart, retaining existing reservations.
ALTER TABLE message_calls ADD COLUMN responses_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    responses_simple=0 OR (responses_simple=1 AND responses_http_stream IS NOT NULL
        AND responses_ws_bridge=0 AND chat_upstream IS NULL AND provider_messages=0
        AND chat_platform IS NOT 'typesafe' AND search_quota_platform IS NULL
        AND grok_search_endpoint IS NULL AND coalesce(price_version,'') NOT IN
            ('embeddings-v1','alpha-search-v1','alpha-search-hosted-v1','grok-voice-v1')
        AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);
CREATE TRIGGER message_call_responses_http_billing_mode BEFORE UPDATE OF responses_simple,meter_windows ON message_calls
WHEN NEW.responses_simple<>OLD.responses_simple OR (OLD.responses_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Responses HTTP billing policy is immutable'); END;

DROP VIEW pending_wallet_estimates;
CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND messages_simple=0 AND gemini_simple=0 AND media_simple=0 AND embeddings_simple=0 AND alpha_search_simple=0 AND chat_simple=0 AND responses_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();
