-- Preserve each WebSocket turn's admission policy across retries and recovery.
ALTER TABLE message_calls ADD COLUMN ws_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    ws_simple=0 OR (ws_simple=1 AND tariff='responses-mini-v1' AND responses_simple=0
        AND (responses_http_stream IS NULL OR responses_ws_bridge=1)
        AND (chat_platform IS NULL OR chat_platform='grok') AND chat_upstream IS NULL
        AND provider_messages=0 AND gemini_upstream IS NULL AND grok_search_endpoint IS NULL
        AND coalesce(price_version,'') NOT IN ('embeddings-v1','alpha-search-v1','alpha-search-hosted-v1',
            'grok-voice-v1','images-count-v1','images-v2','videos-v1')
        AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);
CREATE TRIGGER message_call_ws_billing_mode BEFORE UPDATE OF ws_simple,meter_windows ON message_calls
WHEN NEW.ws_simple<>OLD.ws_simple OR (OLD.ws_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Responses WebSocket billing policy is immutable'); END;

DROP VIEW pending_wallet_estimates;
CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND messages_simple=0 AND gemini_simple=0 AND media_simple=0 AND embeddings_simple=0 AND alpha_search_simple=0 AND chat_simple=0 AND responses_simple=0 AND ws_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();
