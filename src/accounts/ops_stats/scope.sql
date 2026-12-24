WITH scoped AS (
  SELECT a.id,a.name,a.platform,d.concurrency,d.status,d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AS schedulable,
    d.status='error' AS has_error,
    CASE WHEN d.status<>'error' AND d.rate_limit_reset_at>?1 THEN d.rate_limit_reset_at END AS rate_reset,
    CASE WHEN d.status<>'error' AND d.overload_until>?1 THEN d.overload_until END AS overload,
    CASE WHEN d.temp_unschedulable_until>?1 THEN d.temp_unschedulable_until END AS temporary
  FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
  WHERE a.deleted_at IS NULL AND (?2='' OR a.platform=?2)
    AND (?3 IS NULL OR EXISTS(SELECT 1 FROM upstream_account_groups m JOIN groups g ON g.id=m.group_id
        WHERE m.account_id=a.id AND m.group_id=?3 AND g.deleted_at IS NULL))
), flags AS (
  SELECT *,status='active' AND schedulable AND rate_reset IS NULL AND overload IS NULL AND temporary IS NULL AS available
  FROM scoped
)
