-- Source rollups survive removal of usage logs and account archival.
CREATE TABLE account_profit_daily_rollups (
    account_id TEXT NOT NULL,
    bucket_date TEXT NOT NULL,
    account_name_snapshot TEXT NOT NULL,
    requests INTEGER NOT NULL,
    tokens INTEGER NOT NULL,
    revenue_e10 TEXT NOT NULL,
    cost_e10 TEXT NOT NULL,
    profit_e10 TEXT NOT NULL,
    PRIMARY KEY (account_id, bucket_date)
) STRICT, WITHOUT ROWID;
