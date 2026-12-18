, events AS (
    SELECT measured_us AS at_us, 1 AS requests,tokens,0 AS switches FROM usage
    UNION ALL
    SELECT created_us,CASE WHEN status_code>=400 THEN 1 ELSE 0 END,0,switches FROM errors
)
SELECT at_us-((at_us%?5+?5)%?5) AS bucket_us,sum(requests),coalesce(sum(tokens),0),
       sum(switches),count(*) FILTER(WHERE switches IS NULL)
FROM events GROUP BY bucket_us ORDER BY bucket_us
