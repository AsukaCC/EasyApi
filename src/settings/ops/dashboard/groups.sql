, events AS (
    SELECT group_id,tokens FROM usage WHERE group_platform=?3
    UNION ALL SELECT group_id,0 FROM errors WHERE status_code>=400
)
SELECT e.group_id,coalesce(g.name,''),count(*),coalesce(sum(tokens),0)
FROM events e LEFT JOIN groups g ON g.id=e.group_id WHERE e.group_id IS NOT NULL
GROUP BY e.group_id ORDER BY count(*) DESC,e.group_id LIMIT 10
