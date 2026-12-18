CREATE TABLE user_platform_quotas (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    platform TEXT NOT NULL,
    daily_limit_usd TEXT,
    weekly_limit_usd TEXT,
    monthly_limit_usd TEXT,
    daily_usage_usd TEXT NOT NULL,
    weekly_usage_usd TEXT NOT NULL,
    monthly_usage_usd TEXT NOT NULL,
    daily_window_start INTEGER,
    weekly_window_start INTEGER,
    monthly_window_start INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;

CREATE UNIQUE INDEX user_platform_quotas_active ON user_platform_quotas(user_id, platform)
WHERE deleted_at IS NULL;
CREATE INDEX user_platform_quotas_owner ON user_platform_quotas(user_id);

CREATE TABLE legacy_platform_quota_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0)
) STRICT;
