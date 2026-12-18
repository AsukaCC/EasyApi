WITH grouped AS (
    SELECT platform,group_id,sum(success_count) success,sum(error_count_total) total,sum(business_limited_count) limited,sum(error_count_sla) sla,
        sum(upstream_error_count_excl_429_529) provider,sum(upstream_429_count) upstream_429,sum(upstream_529_count) upstream_529,
        sum(token_consumed) tokens,sum(ttft_sample_count) ttft_count,
        sum(1.0*duration_p50_ms*success_count)/nullif(sum(success_count) FILTER(WHERE duration_p50_ms IS NOT NULL),0) d50,
        sum(1.0*duration_p90_ms*success_count)/nullif(sum(success_count) FILTER(WHERE duration_p90_ms IS NOT NULL),0) d90,
        max(duration_p95_ms) d95,max(duration_p99_ms) d99,
        sum(duration_avg_ms*success_count)/nullif(sum(success_count) FILTER(WHERE duration_avg_ms IS NOT NULL),0) davg,max(duration_max_ms) dmax,
        sum(1.0*ttft_p50_ms*ttft_sample_count)/nullif(sum(ttft_sample_count) FILTER(WHERE ttft_p50_ms IS NOT NULL),0) f50,
        sum(1.0*ttft_p90_ms*ttft_sample_count)/nullif(sum(ttft_sample_count) FILTER(WHERE ttft_p90_ms IS NOT NULL),0) f90,
        max(ttft_p95_ms) f95,max(ttft_p99_ms) f99,
        sum(ttft_avg_ms*ttft_sample_count)/nullif(sum(ttft_sample_count) FILTER(WHERE ttft_avg_ms IS NOT NULL),0) favg,max(ttft_max_ms) fmax
    FROM ops_metrics_hourly WHERE bucket_us>=?1 AND bucket_us<?2 GROUP BY platform,group_id
)
SELECT ?1,platform,group_id,success,total,limited,sla,provider,upstream_429,upstream_529,tokens,ttft_count,
       CASE WHEN abs(d50-cast(d50 AS INTEGER))=0.5 AND cast(d50 AS INTEGER)%2=0 THEN cast(d50 AS INTEGER) ELSE round(d50) END,
       CASE WHEN abs(d90-cast(d90 AS INTEGER))=0.5 AND cast(d90 AS INTEGER)%2=0 THEN cast(d90 AS INTEGER) ELSE round(d90) END,
       d95,d99,davg,dmax,
       CASE WHEN abs(f50-cast(f50 AS INTEGER))=0.5 AND cast(f50 AS INTEGER)%2=0 THEN cast(f50 AS INTEGER) ELSE round(f50) END,
       CASE WHEN abs(f90-cast(f90 AS INTEGER))=0.5 AND cast(f90 AS INTEGER)%2=0 THEN cast(f90 AS INTEGER) ELSE round(f90) END,
       f95,f99,favg,fmax,?3,?3 FROM grouped
