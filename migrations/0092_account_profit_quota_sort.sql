-- Keep existing projections until their replacement can be read from the envelope.
CREATE INDEX account_quota_pending_projection ON upstream_account_data(account_id)
WHERE json_type(quota_projection,'$.profit_sort_percent') IS NULL;
