-- Preserve the billing policy selected before the standalone search is sent.
ALTER TABLE message_calls ADD COLUMN grok_search_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    grok_search_simple=0 OR (grok_search_simple=1 AND grok_search_endpoint IS NOT NULL
        AND price_version IS NOT NULL AND price_version IN ('grok-web-search-v1','grok-x-search-v1')
        AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);
CREATE TRIGGER message_call_grok_search_billing_mode BEFORE UPDATE OF grok_search_simple,meter_windows ON message_calls
WHEN NEW.grok_search_simple<>OLD.grok_search_simple OR (OLD.grok_search_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Grok search billing policy is immutable'); END;

DROP VIEW pending_wallet_estimates;
CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND messages_simple=0 AND gemini_simple=0 AND media_simple=0 AND embeddings_simple=0 AND alpha_search_simple=0 AND chat_simple=0 AND responses_simple=0 AND ws_simple=0 AND voice_simple=0 AND grok_search_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();
