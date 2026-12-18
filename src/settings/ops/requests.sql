, usage_counts AS (
    SELECT count(*) success,coalesce(sum(tokens),0) tokens FROM usage
), error_counts AS (
    SELECT count(*) FILTER(WHERE status_code>=400) error_total,
           count(*) FILTER(WHERE status_code>=400 AND limited) limited,
           count(*) FILTER(WHERE status_code>=400 AND NOT limited) error_sla,
           count(*) FILTER(WHERE provider AND NOT limited AND upstream_status NOT IN (429,529)) provider,
           count(*) FILTER(WHERE provider AND NOT limited AND upstream_status=429) provider_429,
           count(*) FILTER(WHERE provider AND NOT limited AND upstream_status=529) provider_529,
           coalesce(sum(switches),0) switches,
           count(*) FILTER(WHERE limited IS NULL OR provider IS NULL) unknown
    FROM errors
)
SELECT usage_counts.*,error_counts.* FROM mode CROSS JOIN usage_counts CROSS JOIN error_counts WHERE mode.errors_ready
