SELECT count(*) AS buckets,
       coalesce(sum(success_count),0) AS success,
       coalesce(sum(token_consumed),0) AS tokens,
       coalesce(sum(error_count_total),0) AS error_total,
       coalesce(sum(business_limited_count),0) AS limited,
       coalesce(sum(error_count_sla),0) AS error_sla,
       coalesce(sum(upstream_error_count_excl_429_529),0) AS provider,
       coalesce(sum(upstream_429_count),0) AS provider_429,
       coalesce(sum(upstream_529_count),0) AS provider_529,
       coalesce(sum(ttft_sample_count),0) AS samples,
       cast(round(sum(1.0*duration_p50_ms*success_count) FILTER(WHERE success_count>0)
          /nullif(sum(success_count) FILTER(WHERE success_count>0 AND duration_p50_ms IS NOT NULL),0)) AS INTEGER) AS duration_p50_ms,
       cast(round(sum(1.0*duration_p90_ms*success_count) FILTER(WHERE success_count>0)
          /nullif(sum(success_count) FILTER(WHERE success_count>0 AND duration_p90_ms IS NOT NULL),0)) AS INTEGER) AS duration_p90_ms,
       max(duration_p95_ms) AS duration_p95_ms,
       max(duration_p99_ms) AS duration_p99_ms,
       cast(round(sum(1.0*duration_avg_ms*success_count) FILTER(WHERE success_count>0)
          /nullif(sum(success_count) FILTER(WHERE success_count>0 AND duration_avg_ms IS NOT NULL),0)) AS INTEGER) AS duration_avg_ms,
       max(duration_max_ms) AS duration_max_ms,
       cast(round(sum(1.0*ttft_p50_ms*ttft_sample_count) FILTER(WHERE ttft_sample_count>0)
          /nullif(sum(ttft_sample_count) FILTER(WHERE ttft_sample_count>0 AND ttft_p50_ms IS NOT NULL),0)) AS INTEGER) AS ttft_p50_ms,
       cast(round(sum(1.0*ttft_p90_ms*ttft_sample_count) FILTER(WHERE ttft_sample_count>0)
          /nullif(sum(ttft_sample_count) FILTER(WHERE ttft_sample_count>0 AND ttft_p90_ms IS NOT NULL),0)) AS INTEGER) AS ttft_p90_ms,
       max(ttft_p95_ms) AS ttft_p95_ms,
       max(ttft_p99_ms) AS ttft_p99_ms,
       cast(round(sum(1.0*ttft_avg_ms*ttft_sample_count) FILTER(WHERE ttft_sample_count>0)
          /nullif(sum(ttft_sample_count) FILTER(WHERE ttft_sample_count>0 AND ttft_avg_ms IS NOT NULL),0)) AS INTEGER) AS ttft_avg_ms,
       max(ttft_max_ms) AS ttft_max_ms
FROM ops_metrics_hourly WHERE bucket_us>=?1 AND bucket_us<?2 AND group_id IS ?4
  AND ((?3<>'' AND platform=?3) OR (?3='' AND (?4 IS NOT NULL OR platform IS NULL)))
