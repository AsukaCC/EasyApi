-- A Messages receipt carries its original billing policy through restart and recovery.
ALTER TABLE message_calls ADD COLUMN messages_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    messages_simple=0 OR (messages_simple=1 AND (tariff='messages-v1' OR provider_messages=1)
        AND fingerprint_request_id IS NULL AND gemini_simple=0 AND media_simple=0
        AND subscription_id IS NULL AND meter_total=0 AND meter_account=0 AND dynamic_rule IS NULL)
);
CREATE TRIGGER message_call_messages_billing_mode BEFORE UPDATE OF messages_simple,meter_windows ON message_calls
WHEN NEW.messages_simple<>OLD.messages_simple OR (OLD.messages_simple=1 AND NEW.meter_windows<>OLD.meter_windows)
BEGIN SELECT RAISE(ABORT,'Messages billing policy is immutable'); END;

CREATE VIEW pending_wallet_estimates AS
    SELECT user_id,estimate FROM message_calls
    WHERE subscription_id IS NULL AND state<>'settled'
      AND messages_simple=0 AND gemini_simple=0 AND media_simple=0
      AND (fingerprint_request_id IS NULL OR state<>'sending' OR created_us>(unixepoch()-600)*1000000)
    UNION ALL
    SELECT user_id,estimate FROM grok_video_jobs
    WHERE subscription_id IS NULL AND task_tag IS NULL AND hold_until>unixepoch();
