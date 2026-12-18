CREATE TABLE legacy_group_rollup_state (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    closed_before TEXT,
    retained_us INTEGER,
    timezone_name TEXT,
    CHECK((closed_before IS NULL)=(retained_us IS NULL) AND (closed_before IS NULL)=(timezone_name IS NULL))
) STRICT;
CREATE TABLE legacy_group_daily_rollups (
    bucket_date TEXT NOT NULL,
    group_id TEXT NOT NULL,
    actual_cost TEXT NOT NULL,
    PRIMARY KEY(bucket_date, group_id)
) STRICT;
