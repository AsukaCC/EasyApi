CREATE TABLE ops_cleanup_schedule_state (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    last_slot_us INTEGER NOT NULL
) STRICT;
-- The three older projections omitted unattributed CountTokens rows. Retention
-- only needs their original identity and timestamp, never their diagnostics.
CREATE TABLE ops_unowned_count_errors (
    id TEXT PRIMARY KEY NOT NULL,
    created_us INTEGER NOT NULL
) STRICT;
CREATE INDEX ops_unowned_count_age ON ops_unowned_count_errors(created_us,id);
CREATE INDEX ops_user_error_age ON user_error_events(created_us,id);
CREATE INDEX ops_alert_event_age ON ops_alert_events(created_us,id);
CREATE INDEX ops_system_metric_age ON ops_system_metrics(created_us,id);
CREATE INDEX ops_hourly_age ON ops_metrics_hourly(bucket_us,id);
CREATE INDEX ops_daily_age ON ops_metrics_daily(bucket_us,id);
