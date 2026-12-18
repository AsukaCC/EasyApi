-- Existing search receipts used the OpenAI platform and ordinary settlement.
ALTER TABLE message_calls ADD COLUMN search_quota_platform TEXT CHECK (
    search_quota_platform IS NULL OR (price_version IS NOT NULL
        AND price_version IN ('alpha-search-v1','alpha-search-hosted-v1') AND length(search_quota_platform)>0)
);
ALTER TABLE message_calls ADD COLUMN alpha_search_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    alpha_search_simple=0 OR (alpha_search_simple=1 AND search_quota_platform IS NOT NULL
        AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);
CREATE TRIGGER message_call_alpha_search_billing_mode
BEFORE UPDATE OF search_quota_platform,alpha_search_simple,meter_windows ON message_calls
WHEN NEW.search_quota_platform IS NOT OLD.search_quota_platform OR NEW.alpha_search_simple<>OLD.alpha_search_simple
    OR (OLD.alpha_search_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Alpha Search billing policy is immutable'); END;

DROP VIEW pending_wallet_estimates;
CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND messages_simple=0 AND gemini_simple=0 AND media_simple=0 AND embeddings_simple=0 AND alpha_search_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();
