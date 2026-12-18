-- hydrateLegacyLiveBillingSnapshot reads the Key's current group and the
-- subscription recorded on the call. The ingress group can be different.
-- RecordUsage resolves a shadow's OAuth parent, but the frozen quota and rate
-- belong to the account that held the call.
CASE WHEN c.legacy_subscription IS NOT NULL
    AND g.platform='openai' AND a.platform='openai' AND (a.parent_account_id IS NULL OR parent.id IS NOT NULL)
    AND (c.legacy_subscription='' OR s.id IS NOT NULL)
THEN json_build_object(
    'GroupID',g.id,'Platform',g.platform,'SubscriptionType',g.subscription_type,
    'SubscriptionID',c.legacy_subscription,'BillingType',CASE WHEN s.id IS NULL THEN 0 ELSE 1 END,
    'RateMultiplier',CASE WHEN g.rate_multiplier>0 THEN g.rate_multiplier ELSE 1 END,
    'RatePlan',NULL,'RealtimePricePerMin',g.audio_realtime_price_per_min,
    'APIKeyQuota',k.quota,'APIKeyRateLimit5h',k.rate_limit_5h,
    'APIKeyRateLimit1d',k.rate_limit_1d,'APIKeyRateLimit7d',k.rate_limit_7d,
    'AccountType',a.type,'AccountRateMultiplier',CASE WHEN a.rate_multiplier>=0 THEN a.rate_multiplier ELSE 1 END,
    'AccountQuotaLimit',a.extra->'quota_limit','AccountQuotaDailyLimit',a.extra->'quota_daily_limit',
    'AccountQuotaWeeklyLimit',a.extra->'quota_weekly_limit'
)::text END
