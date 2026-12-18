, events AS (
    SELECT platform,tokens FROM usage UNION ALL SELECT platform,0 FROM errors WHERE status_code>=400
)
SELECT platform,count(*),coalesce(sum(tokens),0) FROM events
WHERE platform IS NOT NULL AND platform<>'' GROUP BY platform ORDER BY count(*) DESC,platform
