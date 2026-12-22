-- Keep the original usage, revenue and upstream charges for every day.
ALTER TABLE account_profit_daily_rollups DROP COLUMN profit_e10;
DROP TABLE account_profit_settings;
