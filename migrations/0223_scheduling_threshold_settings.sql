CREATE TABLE scheduling_threshold_settings (
    name TEXT PRIMARY KEY CHECK(name = 'account_scheduling_thresholds'),
    value TEXT NOT NULL
) STRICT;
