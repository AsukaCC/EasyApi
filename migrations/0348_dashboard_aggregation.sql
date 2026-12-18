-- Keep historical reporting totals independently of raw receipt retention.
CREATE TABLE dashboard_rollups (
    scope TEXT NOT NULL, period TEXT NOT NULL CHECK(period IN ('hour','day')),
    bucket_us INTEGER NOT NULL, day_us INTEGER NOT NULL, admin INTEGER NOT NULL CHECK(admin IN (0,1)),
    requests INTEGER NOT NULL, input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL,
    cache_create INTEGER NOT NULL, cache_read INTEGER NOT NULL, duration_ms INTEGER NOT NULL,
    base_e10 TEXT NOT NULL, paid_e10 TEXT NOT NULL, account_e14 TEXT NOT NULL, active_users INTEGER NOT NULL,
    CHECK(requests>=0 AND input_tokens>=0 AND output_tokens>=0 AND cache_create>=0 AND cache_read>=0 AND active_users>=0),
    CHECK(length(base_e10)>0 AND base_e10 NOT GLOB '*[^0-9]*'),
    CHECK(length(paid_e10)>0 AND paid_e10 NOT GLOB '*[^0-9]*'),
    CHECK(length(account_e14)>0 AND account_e14 NOT GLOB '*[^0-9]*'),
    PRIMARY KEY(scope,period,bucket_us,admin)
) STRICT, WITHOUT ROWID;
CREATE INDEX dashboard_hourly_day ON dashboard_rollups(scope,day_us) WHERE period='hour';
CREATE TABLE dashboard_hour_users (
    scope TEXT NOT NULL, bucket_us INTEGER NOT NULL, day_us INTEGER NOT NULL, user_id TEXT NOT NULL,
    PRIMARY KEY(scope,bucket_us,user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX dashboard_hour_user_id ON dashboard_hour_users(user_id);
CREATE TABLE dashboard_day_users (
    scope TEXT NOT NULL, day_us INTEGER NOT NULL, user_id TEXT NOT NULL,
    PRIMARY KEY(scope,day_us,user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX dashboard_day_user_id ON dashboard_day_users(user_id);
CREATE TABLE dashboard_watermarks (
    scope TEXT PRIMARY KEY NOT NULL, end_us INTEGER NOT NULL, cleanup_us INTEGER
) STRICT, WITHOUT ROWID;
CREATE TABLE dashboard_aggregation_jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, start_us INTEGER NOT NULL,
    end_us INTEGER NOT NULL, cursor_us INTEGER NOT NULL, scheduled INTEGER NOT NULL CHECK(scheduled IN (0,1)),
    UNIQUE(scope,start_us,end_us), CHECK(cursor_us<end_us)
) STRICT;
CREATE UNIQUE INDEX dashboard_scheduled_job ON dashboard_aggregation_jobs(scope) WHERE scheduled=1;
