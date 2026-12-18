INSERT INTO channel_monitor_daily_rollups(
    monitor_id,model,day_us,total_checks,ok_count,operational_count,degraded_count,
    failed_count,error_count,sum_latency_ms,count_latency,sum_ping_latency_ms,count_ping_latency,computed_us
)
SELECT monitor_id,model,?1,count(*),sum(status IN ('operational','degraded')),
    sum(status='operational'),sum(status='degraded'),sum(status='failed'),sum(status='error'),
    coalesce(sum(latency_ms),0),count(latency_ms),coalesce(sum(ping_latency_ms),0),count(ping_latency_ms),?3
FROM channel_monitor_histories WHERE checked_us>=?1 AND checked_us<?2
GROUP BY monitor_id,model
ON CONFLICT(monitor_id,model,day_us) DO UPDATE SET
    total_checks=excluded.total_checks,ok_count=excluded.ok_count,operational_count=excluded.operational_count,
    degraded_count=excluded.degraded_count,failed_count=excluded.failed_count,error_count=excluded.error_count,
    sum_latency_ms=excluded.sum_latency_ms,count_latency=excluded.count_latency,
    sum_ping_latency_ms=excluded.sum_ping_latency_ms,count_ping_latency=excluded.count_ping_latency,computed_us=excluded.computed_us
