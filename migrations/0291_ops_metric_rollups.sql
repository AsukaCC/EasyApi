CREATE TABLE ops_metrics_hourly (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),1,8) || '-' ||
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),9,4) || '-7' ||
        substr(lower(hex(randomblob(2))),2) || '-8' || substr(lower(hex(randomblob(2))),2) ||
        '-' || lower(hex(randomblob(6)))
    ),
    bucket_us INTEGER NOT NULL,
    platform TEXT,
    group_id TEXT,
    success_count INTEGER NOT NULL,
    error_count_total INTEGER NOT NULL,
    business_limited_count INTEGER NOT NULL,
    error_count_sla INTEGER NOT NULL,
    upstream_error_count_excl_429_529 INTEGER NOT NULL,
    upstream_429_count INTEGER NOT NULL,
    upstream_529_count INTEGER NOT NULL,
    token_consumed INTEGER NOT NULL,
    ttft_sample_count INTEGER NOT NULL,
    duration_p50_ms INTEGER,
    duration_p90_ms INTEGER,
    duration_p95_ms INTEGER,
    duration_p99_ms INTEGER,
    duration_avg_ms REAL,
    duration_max_ms INTEGER,
    ttft_p50_ms INTEGER,
    ttft_p90_ms INTEGER,
    ttft_p95_ms INTEGER,
    ttft_p99_ms INTEGER,
    ttft_avg_ms REAL,
    ttft_max_ms INTEGER,
    computed_us INTEGER NOT NULL,
    created_us INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX ops_hourly_dimension ON ops_metrics_hourly(bucket_us,coalesce(platform,''),coalesce(group_id,'00000000-0000-0000-0000-000000000000'));
CREATE INDEX ops_hourly_platform ON ops_metrics_hourly(platform,bucket_us) WHERE group_id IS NULL;
CREATE INDEX ops_hourly_group ON ops_metrics_hourly(group_id,bucket_us) WHERE group_id IS NOT NULL;

CREATE TABLE ops_metrics_daily (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),1,8) || '-' ||
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),9,4) || '-7' ||
        substr(lower(hex(randomblob(2))),2) || '-8' || substr(lower(hex(randomblob(2))),2) ||
        '-' || lower(hex(randomblob(6)))
    ),
    bucket_us INTEGER NOT NULL,
    platform TEXT,
    group_id TEXT,
    success_count INTEGER NOT NULL,
    error_count_total INTEGER NOT NULL,
    business_limited_count INTEGER NOT NULL,
    error_count_sla INTEGER NOT NULL,
    upstream_error_count_excl_429_529 INTEGER NOT NULL,
    upstream_429_count INTEGER NOT NULL,
    upstream_529_count INTEGER NOT NULL,
    token_consumed INTEGER NOT NULL,
    ttft_sample_count INTEGER NOT NULL,
    duration_p50_ms INTEGER,
    duration_p90_ms INTEGER,
    duration_p95_ms INTEGER,
    duration_p99_ms INTEGER,
    duration_avg_ms REAL,
    duration_max_ms INTEGER,
    ttft_p50_ms INTEGER,
    ttft_p90_ms INTEGER,
    ttft_p95_ms INTEGER,
    ttft_p99_ms INTEGER,
    ttft_avg_ms REAL,
    ttft_max_ms INTEGER,
    computed_us INTEGER NOT NULL,
    created_us INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX ops_daily_dimension ON ops_metrics_daily(bucket_us,coalesce(platform,''),coalesce(group_id,'00000000-0000-0000-0000-000000000000'));
CREATE INDEX ops_daily_platform ON ops_metrics_daily(platform,bucket_us) WHERE group_id IS NULL;
CREATE INDEX ops_daily_group ON ops_metrics_daily(group_id,bucket_us) WHERE group_id IS NOT NULL;
