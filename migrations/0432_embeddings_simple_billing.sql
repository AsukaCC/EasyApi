-- Recovery must use the billing mode in effect when the request was admitted.
ALTER TABLE message_calls ADD COLUMN embeddings_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    embeddings_simple=0 OR (embeddings_simple=1 AND price_version IS 'embeddings-v1'
        AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);

CREATE TRIGGER message_call_embeddings_billing_mode
BEFORE UPDATE OF embeddings_simple,meter_windows ON message_calls
WHEN NEW.embeddings_simple<>OLD.embeddings_simple
    OR (OLD.embeddings_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Embeddings billing policy is immutable'); END;

DROP VIEW pending_wallet_estimates;
CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND messages_simple=0 AND gemini_simple=0 AND media_simple=0 AND embeddings_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();
