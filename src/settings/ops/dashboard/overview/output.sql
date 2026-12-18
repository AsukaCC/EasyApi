, ranked AS (
    SELECT output_tokens*1000.0/duration_ms AS rate,
           row_number() OVER(ORDER BY output_tokens*1000.0/duration_ms)-1 AS pos,count(*) OVER() AS n
    FROM usage WHERE output_tokens>0 AND duration_ms>0 AND raw_kind IN(1,2,3,4) AND NOT image
), points(p) AS (VALUES(5),(10),(50)), positions AS (
    SELECT *, (n-1)*p/100 AS lo,(n-1)*p%100 AS fraction FROM ranked CROSS JOIN points
)
SELECT p,max(rate) FILTER(WHERE pos=lo)*(100-fraction)/100.0
       + coalesce(max(rate) FILTER(WHERE pos=lo+1),max(rate) FILTER(WHERE pos=lo))*fraction/100.0,
       avg(rate),max(n)
FROM positions GROUP BY p
