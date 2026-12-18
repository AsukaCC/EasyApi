, events AS (
    SELECT measured_us AS at_us,tokens FROM usage UNION ALL SELECT created_us,0 FROM errors WHERE status_code>=400
), minutes AS (
    SELECT count(*) AS requests,sum(tokens) AS tokens FROM events GROUP BY at_us-((at_us%60000000+60000000)%60000000)
)
SELECT coalesce(max(requests),0),coalesce(max(tokens),0) FROM minutes
