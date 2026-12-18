CREATE TABLE legacy_account_profit_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    stored_days INTEGER NOT NULL CHECK(stored_days>=0),
    settings INTEGER NOT NULL CHECK(settings>=0)
) STRICT;
CREATE TABLE legacy_account_profit_days (
    account_id TEXT NOT NULL, bucket_date TEXT NOT NULL, account_name_snapshot TEXT NOT NULL,
    request_count INTEGER NOT NULL, total_tokens INTEGER NOT NULL,
    revenue_points TEXT NOT NULL, cost_usd TEXT NOT NULL, profit_points TEXT NOT NULL,
    computed_us INTEGER NOT NULL, created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL,
    PRIMARY KEY(account_id,bucket_date)
) STRICT, WITHOUT ROWID;
CREATE TABLE legacy_account_profit_settings (
    account_id TEXT PRIMARY KEY NOT NULL, subscription_cost_points TEXT NOT NULL,
    created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
