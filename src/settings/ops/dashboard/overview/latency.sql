, samples(kind,value) AS (
    SELECT 'duration',duration_ms FROM usage WHERE duration_ms IS NOT NULL
    UNION ALL SELECT 'ttft',first_token_ms FROM usage WHERE first_token_ms IS NOT NULL
), ranked AS (
    SELECT *, row_number() OVER(PARTITION BY kind ORDER BY value)-1 AS pos,
           count(*) OVER(PARTITION BY kind) AS n FROM samples
), points(p) AS (VALUES(50),(90),(95),(99)), positions AS (
    SELECT *, (n-1)*p/100 AS lo,(n-1)*p%100 AS fraction FROM ranked CROSS JOIN points
)
SELECT kind,p,cast(round(max(value) FILTER(WHERE pos=lo)*(100-fraction)/100.0
       + coalesce(max(value) FILTER(WHERE pos=lo+1),max(value) FILTER(WHERE pos=lo))*fraction/100.0) AS INTEGER),
       cast(round(avg(value)) AS INTEGER),max(value),max(n)
FROM positions GROUP BY kind,p
