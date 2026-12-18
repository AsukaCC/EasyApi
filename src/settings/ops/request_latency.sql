WITH duration AS (
    SELECT duration_ms duration,first_token_ms ttft
    FROM visible_native_usage_history WHERE measured_us>=?1 AND measured_us<?2
      AND (SELECT native_dispatch FROM installation WHERE singleton=1)=1
    UNION ALL
    SELECT duration_ms,doc->>'first_token_ms' FROM legacy_usage_history WHERE measured_us>=?1 AND measured_us<?2
      AND (SELECT native_dispatch FROM installation WHERE singleton=1)=0
), samples AS (
    SELECT 'duration' kind,duration value FROM duration WHERE duration IS NOT NULL
    UNION ALL SELECT 'ttft',ttft FROM duration WHERE ttft IS NOT NULL
), ranked AS (
    SELECT kind,value,row_number() OVER(PARTITION BY kind ORDER BY value)-1 AS pos,
           count(*) OVER(PARTITION BY kind) AS n
    FROM samples
), points(p) AS (VALUES (50),(90),(95),(99)), positions AS (
    SELECT kind,value,pos,p,(n-1)*p/100 AS lo,(n-1)*p%100 AS fraction FROM ranked CROSS JOIN points
)
SELECT kind,p,round(max(value) FILTER(WHERE pos=lo)*(100-fraction)/100.0
       + coalesce(max(value) FILTER(WHERE pos=lo+1),max(value) FILTER(WHERE pos=lo))*fraction/100.0) AS percentile,
       round(avg(value),1) average,max(value) maximum
FROM positions GROUP BY kind,p
