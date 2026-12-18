SELECT upstream_status,count(*) AS total,count(*) FILTER(WHERE NOT limited),count(*) FILTER(WHERE limited),
       count(*) FILTER(WHERE limited IS NULL)
FROM errors WHERE status_code>=400 GROUP BY upstream_status ORDER BY total DESC,upstream_status LIMIT 20
