-- A resolution is part of each primary key. The all-zero UUID is a real
-- upstream dimension (ungrouped traffic / all users in a latency histogram).
CREATE TABLE monitor_metrics (
    bucket_seconds INTEGER NOT NULL DEFAULT 60 CHECK(bucket_seconds IN (60,300,3600,43200,86400)),
    bucket_us INTEGER NOT NULL, platform TEXT NOT NULL, group_id TEXT NOT NULL, model TEXT NOT NULL,
    success_requests INTEGER NOT NULL, error_requests INTEGER NOT NULL,
    upstream_affected_requests INTEGER NOT NULL, upstream_attempt_count INTEGER NOT NULL,
    input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL,
    cache_creation_tokens INTEGER NOT NULL, cache_read_tokens INTEGER NOT NULL,
    ttft_sum_ms INTEGER NOT NULL, ttft_count INTEGER NOT NULL,
    duration_sum_ms INTEGER NOT NULL, duration_count INTEGER NOT NULL, computed_us INTEGER NOT NULL,
    PRIMARY KEY(bucket_seconds,bucket_us,platform,group_id,model)
) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_user_metrics (
    bucket_seconds INTEGER NOT NULL DEFAULT 60 CHECK(bucket_seconds IN (60,300,3600,43200,86400)),
    bucket_us INTEGER NOT NULL, platform TEXT NOT NULL, group_id TEXT NOT NULL, model TEXT NOT NULL, user_id TEXT NOT NULL,
    success_requests INTEGER NOT NULL, error_requests INTEGER NOT NULL,
    input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL,
    cache_creation_tokens INTEGER NOT NULL, cache_read_tokens INTEGER NOT NULL,
    ttft_sum_ms INTEGER NOT NULL, ttft_count INTEGER NOT NULL,
    duration_sum_ms INTEGER NOT NULL, duration_count INTEGER NOT NULL, computed_us INTEGER NOT NULL,
    PRIMARY KEY(bucket_seconds,bucket_us,platform,group_id,model,user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX monitor_user_metrics_by_user ON monitor_user_metrics(user_id,bucket_seconds,bucket_us);
CREATE TABLE monitor_error_metrics (
    bucket_seconds INTEGER NOT NULL DEFAULT 60 CHECK(bucket_seconds IN (60,300,3600,43200,86400)),
    bucket_us INTEGER NOT NULL, platform TEXT NOT NULL, group_id TEXT NOT NULL, model TEXT NOT NULL,
    error_category TEXT NOT NULL, taxonomy_version INTEGER NOT NULL, error_requests INTEGER NOT NULL,
    PRIMARY KEY(bucket_seconds,bucket_us,platform,group_id,model,error_category,taxonomy_version)
) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_latency_histograms (
    bucket_seconds INTEGER NOT NULL DEFAULT 60 CHECK(bucket_seconds IN (60,300,3600,43200,86400)),
    bucket_us INTEGER NOT NULL, platform TEXT NOT NULL, group_id TEXT NOT NULL, model TEXT NOT NULL,
    user_id TEXT NOT NULL, metric TEXT NOT NULL CHECK(metric IN ('ttft','duration')),
    upper_bound_ms INTEGER NOT NULL, sample_count INTEGER NOT NULL,
    PRIMARY KEY(bucket_seconds,bucket_us,platform,group_id,model,user_id,metric,upper_bound_ms)
) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_watermarks (
    id INTEGER PRIMARY KEY CHECK(id=1),
    usage_coverage_start_us INTEGER, error_coverage_start_us INTEGER,
    data_through_us INTEGER, last_successful_us INTEGER, backfill_cursor_us INTEGER, updated_us INTEGER NOT NULL
) STRICT;
