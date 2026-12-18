ALTER TABLE user_error_events ADD COLUMN ops_business_limited INTEGER CHECK(ops_business_limited IN (0,1));
ALTER TABLE user_error_events ADD COLUMN ops_provider INTEGER CHECK(ops_provider IN (0,1));
ALTER TABLE user_error_events ADD COLUMN ops_switches INTEGER CHECK(ops_switches>=0);
CREATE INDEX user_errors_ops_time ON user_error_events(created_us) WHERE is_count_tokens=0;
CREATE TABLE ops_imported_errors (
    id TEXT NOT NULL PRIMARY KEY,
    created_us INTEGER NOT NULL,
    group_id TEXT,
    platform TEXT,
    status_code INTEGER,
    upstream_status_code INTEGER,
    business_limited INTEGER NOT NULL,
    provider INTEGER NOT NULL,
    switches INTEGER NOT NULL
) STRICT;
CREATE INDEX ops_imported_errors_time ON ops_imported_errors(created_us);
CREATE TABLE ops_request_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL
) STRICT;
