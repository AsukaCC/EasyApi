-- Only provider observations populate these fields. Never infer cooldowns from historical errors.
ALTER TABLE upstream_account_data ADD COLUMN rate_limited_at INTEGER;
ALTER TABLE upstream_account_data ADD COLUMN rate_limit_reset_at INTEGER;
ALTER TABLE upstream_account_data ADD COLUMN overload_until INTEGER;
ALTER TABLE upstream_account_data ADD COLUMN fable_limit_until INTEGER;
