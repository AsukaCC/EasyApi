SELECT created_us-((created_us%?5+?5)%?5) AS bucket_us,
       count(*) FILTER(WHERE status_code>=400),
       count(*) FILTER(WHERE status_code>=400 AND limited),
       count(*) FILTER(WHERE status_code>=400 AND NOT limited),
       count(*) FILTER(WHERE provider AND NOT limited AND upstream_status NOT IN(429,529)),
       count(*) FILTER(WHERE provider AND NOT limited AND upstream_status=429),
       count(*) FILTER(WHERE provider AND NOT limited AND upstream_status=529),
       count(*) FILTER(WHERE limited IS NULL OR provider IS NULL)
FROM errors GROUP BY bucket_us ORDER BY bucket_us
