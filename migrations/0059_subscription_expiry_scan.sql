-- These views describe eligibility, not an instruction to run the worker on import.
CREATE INDEX subscription_expiry_active ON user_subscriptions(expires_at_us)
 WHERE deleted_at IS NULL AND status='active';

CREATE VIEW subscription_expiry_verified AS
 SELECT 1 AS verified FROM subscription_read_policy WHERE pending_known AND cards_known;

CREATE VIEW subscription_expiry_queue AS
 SELECT p.* FROM pending_subscriptions p WHERE p.status='PENDING' AND (
   EXISTS(SELECT 1 FROM subscription_expiry_verified) OR
   (p.source_type='default_subscription' AND p.reset_card_count=0 AND EXISTS(
      SELECT 1 FROM default_subscription_jobs j WHERE j.user_id=p.user_id AND j.outcome='pending'
      AND p.source_id=j.user_id||':'||j.group_id AND p.group_id=j.group_id COLLATE NOCASE)));
