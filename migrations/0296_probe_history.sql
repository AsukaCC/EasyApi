-- Fixed upstream retains these archives after retiring active probes.
CREATE TABLE channel_monitor_histories (
    id TEXT PRIMARY KEY NOT NULL,
    monitor_id TEXT NOT NULL,
    model TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('operational','degraded','failed','error')),
    latency_ms INTEGER,
    ping_latency_ms INTEGER,
    message TEXT NOT NULL,
    quota TEXT CHECK(quota IS NULL OR json_valid(quota)),
    checked_us INTEGER NOT NULL
) STRICT;
CREATE INDEX probe_history_time ON channel_monitor_histories(checked_us,id);
CREATE INDEX probe_history_monitor ON channel_monitor_histories(monitor_id,model,checked_us DESC);
CREATE TABLE channel_monitor_daily_rollups (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),1,8) || '-' ||
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),9,4) || '-7' ||
        substr(lower(hex(randomblob(2))),2) || '-8' || substr(lower(hex(randomblob(2))),2) ||
        '-' || lower(hex(randomblob(6)))
    ),
    monitor_id TEXT NOT NULL,
    model TEXT NOT NULL,
    day_us INTEGER NOT NULL,
    total_checks INTEGER NOT NULL,
    ok_count INTEGER NOT NULL,
    operational_count INTEGER NOT NULL,
    degraded_count INTEGER NOT NULL,
    failed_count INTEGER NOT NULL,
    error_count INTEGER NOT NULL,
    sum_latency_ms INTEGER NOT NULL,
    count_latency INTEGER NOT NULL,
    sum_ping_latency_ms INTEGER NOT NULL,
    count_ping_latency INTEGER NOT NULL,
    computed_us INTEGER NOT NULL,
    UNIQUE(monitor_id,model,day_us)
) STRICT;
CREATE INDEX probe_rollup_time ON channel_monitor_daily_rollups(day_us,id);
CREATE TABLE channel_monitor_aggregation_watermark (
    id INTEGER PRIMARY KEY CHECK(id=1),
    day_us INTEGER,
    updated_us INTEGER NOT NULL
) STRICT;
