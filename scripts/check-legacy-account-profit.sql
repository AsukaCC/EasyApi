-- Run with psql -X -v ON_ERROR_STOP=1 -v stats_timezone='<application timezone>'.
-- Only aggregate counts leave the source. Compare account IDs as stored by the pinned Go reader.
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL TIME ZONE :'stats_timezone';
WITH detail_days AS (
    SELECT account_id::text AS account_id, created_at::date AS bucket_date,
           count(*) AS requests
    FROM public.usage_logs
    GROUP BY account_id, created_at::date
), days AS (
    SELECT r.account_id AS stored_id, d.account_id AS detail_id,
           r.request_count AS stored_requests, d.requests AS detail_requests,
           r.profit_points, r.revenue_points, r.cost_usd, r.account_name_snapshot
    FROM public.account_profit_daily_rollups r
    FULL OUTER JOIN detail_days d USING (account_id, bucket_date)
), reused_names AS (
    SELECT name FROM public.accounts WHERE name <> ''
    GROUP BY name HAVING count(*) > 1
)
SELECT jsonb_build_object(
    'timezone', current_setting('TimeZone'),
    'stored_days', count(stored_id),
    'detail_only_days', count(*) FILTER (WHERE stored_id IS NULL),
    'stored_only_days', count(*) FILTER (WHERE detail_id IS NULL),
    'days_with_both', count(*) FILTER (WHERE stored_id IS NOT NULL AND detail_id IS NOT NULL),
    'different_request_counts_with_both', count(*) FILTER (WHERE stored_requests <> detail_requests),
    'stored_profit_differs_from_rounded_difference', count(*) FILTER (WHERE profit_points <> revenue_points - cost_usd),
    'archived_account_stored_days', count(*) FILTER (WHERE a.deleted_at IS NOT NULL),
    'missing_account_stored_days', count(*) FILTER (WHERE stored_id IS NOT NULL AND a.id IS NULL),
    'numeric_id_stored_days', count(*) FILTER (WHERE stored_id ~ '^[0-9]+$'),
    'numeric_id_settings', (SELECT count(*) FROM public.account_profit_settings WHERE account_id ~ '^[0-9]+$'),
    'snapshot_names_matching_multiple_accounts_days', count(reused_names.name),
    'snapshot_names_different_from_owner_days', count(*) FILTER (
        WHERE account_name_snapshot <> '' AND account_name_snapshot <> a.name
    ),
    'subscription_cost_settings', (SELECT count(*) FROM public.account_profit_settings),
    'missing_account_settings', (
        SELECT count(*) FROM public.account_profit_settings s
        WHERE NOT EXISTS (SELECT 1 FROM public.accounts owner WHERE owner.id::text = s.account_id)
    )
)
FROM days
LEFT JOIN public.accounts a ON a.id::text = days.stored_id
LEFT JOIN reused_names ON reused_names.name = days.account_name_snapshot;
COMMIT;
