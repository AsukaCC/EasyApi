-- The legacy user-facing history deliberately omitted unattributed errors
-- and provider diagnostics. Keep only the fields required to rebuild monitoring.
CREATE TABLE monitor_imported_errors (
    id TEXT PRIMARY KEY NOT NULL,
    request_tag TEXT NOT NULL,
    created_us INTEGER NOT NULL,
    user_id TEXT, group_id TEXT, platform TEXT NOT NULL, model TEXT NOT NULL,
    category TEXT NOT NULL, upstream_affected INTEGER NOT NULL CHECK(upstream_affected IN (0,1)),
    upstream_attempts INTEGER NOT NULL CHECK(upstream_attempts>=0)
) STRICT;
CREATE INDEX monitor_imported_errors_time ON monitor_imported_errors(created_us);
CREATE TABLE monitor_error_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    eligible_rows INTEGER NOT NULL CHECK(eligible_rows>=0)
) STRICT;
CREATE INDEX user_errors_monitor_time ON user_error_events(created_us)
    WHERE is_count_tokens=0 AND (status_code>=400 OR kind='cyber_policy');
ALTER TABLE user_error_events ADD COLUMN monitor_request TEXT;
ALTER TABLE user_error_events ADD COLUMN monitor_category TEXT;
ALTER TABLE user_error_events ADD COLUMN monitor_attempts INTEGER NOT NULL DEFAULT 0 CHECK(monitor_attempts>=0);
CREATE TABLE monitor_aggregation_leader (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    owner TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
