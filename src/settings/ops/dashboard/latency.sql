, ranges(ord,label,lo,hi) AS (VALUES
    (1,'0-100ms',NULL,100),(2,'100-200ms',100,200),(3,'200-500ms',200,500),
    (4,'500-1000ms',500,1000),(5,'1000-2000ms',1000,2000),(6,'2000ms+',2000,NULL)
), counts AS (
    SELECT r.ord,count(*) AS n FROM usage JOIN ranges r
        ON (r.lo IS NULL OR duration_ms>=r.lo) AND (r.hi IS NULL OR duration_ms<r.hi)
    WHERE duration_ms IS NOT NULL GROUP BY r.ord
)
SELECT r.label,coalesce(c.n,0) FROM ranges r LEFT JOIN counts c USING(ord) ORDER BY r.ord
