, levels(level) AS (VALUES (0),(1),(2)), entries AS (
    SELECT level,CASE WHEN level>=1 THEN group_platform END AS dim_platform,
           CASE WHEN level=2 THEN group_id END AS dim_group,
           1 success,tokens,duration_ms,first_token_ms,
           0 failed,0 limited,0 provider,0 upstream_status
    FROM usage CROSS JOIN levels WHERE group_platform IS NOT NULL
    UNION ALL
    SELECT level,CASE WHEN level>=1 THEN coalesce(platform,'unknown') END,
           CASE WHEN level=2 THEN group_id END,
           0,0,NULL,NULL,coalesce(status_code,0)>=400,limited,provider,upstream_status
    FROM errors CROSS JOIN levels WHERE level<2 OR group_id IS NOT NULL
), totals AS (
    SELECT level,dim_platform,dim_group,sum(success) success,sum(failed) errors,
           sum(failed AND limited) limited,sum(failed AND NOT limited) sla,
           sum(provider AND NOT limited AND upstream_status NOT IN (429,529)) provider,
           sum(provider AND NOT limited AND upstream_status=429) upstream_429,
           sum(provider AND NOT limited AND upstream_status=529) upstream_529,
           coalesce(sum(tokens),0) tokens,count(first_token_ms) ttft_count
    FROM entries GROUP BY level,dim_platform,dim_group
), samples AS (
    SELECT level,dim_platform,dim_group,0 kind,duration_ms value FROM entries WHERE duration_ms IS NOT NULL
    UNION ALL SELECT level,dim_platform,dim_group,1,first_token_ms FROM entries WHERE first_token_ms IS NOT NULL
), ranked AS (
    SELECT *, row_number() OVER(segment ORDER BY value)-1 pos,count(*) OVER segment n
    FROM samples WINDOW segment AS (PARTITION BY level,dim_platform,dim_group,kind)
), pct(p) AS (VALUES(50),(90),(95),(99)), positions AS (
    SELECT ranked.*,p,(n-1)*p/100 lo,(n-1)*p%100 fraction FROM ranked CROSS JOIN pct
), quantiles AS (
    SELECT level,dim_platform,dim_group,kind,p,
        max(value) FILTER(WHERE pos=lo)*(100-fraction)/100.0
        +coalesce(max(value) FILTER(WHERE pos=lo+1),max(value) FILTER(WHERE pos=lo))*fraction/100.0 AS x,
        avg(value) average,max(value) maximum
    FROM positions GROUP BY level,dim_platform,dim_group,kind,p
), rounded AS (
    -- PostgreSQL converts double precision percentiles to integer with ties to even.
    SELECT *, CASE WHEN abs(x-cast(x AS INTEGER))=0.5 AND cast(x AS INTEGER)%2=0
                   THEN cast(x AS INTEGER) ELSE cast(round(x) AS INTEGER) END quantile FROM quantiles
), latencies AS (
    SELECT level,dim_platform,dim_group,kind,max(quantile) FILTER(WHERE p=50) p50,
           max(quantile) FILTER(WHERE p=90) p90,max(quantile) FILTER(WHERE p=95) p95,
           max(quantile) FILTER(WHERE p=99) p99,max(average) average,max(maximum) maximum
    FROM rounded GROUP BY level,dim_platform,dim_group,kind
)
SELECT ?1,nullif(t.dim_platform,''),t.dim_group,t.success,t.errors,t.limited,t.sla,t.provider,
       t.upstream_429,t.upstream_529,t.tokens,t.ttft_count,
       d.p50,d.p90,d.p95,d.p99,d.average,d.maximum,
       f.p50,f.p90,f.p95,f.p99,f.average,f.maximum,?5,?5
FROM totals t
LEFT JOIN latencies d ON d.level=t.level AND d.dim_platform IS t.dim_platform AND d.dim_group IS t.dim_group AND d.kind=0
LEFT JOIN latencies f ON f.level=t.level AND f.dim_platform IS t.dim_platform AND f.dim_group IS t.dim_group AND f.kind=1
