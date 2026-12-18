, events AS (
    SELECT measured_us at_us, tokens FROM usage
    UNION ALL
    SELECT created_us,0 FROM errors WHERE status_code>=400
), buckets AS (
    SELECT count(*) requests,sum(tokens) tokens,
        count(*) FILTER(WHERE at_us>=?2-60000000) current_requests,
        sum(tokens) FILTER(WHERE at_us>=?2-60000000) current_tokens
    FROM events GROUP BY at_us/60000000
)
SELECT coalesce(sum(requests),0),coalesce(sum(tokens),0),coalesce(max(requests),0),coalesce(max(tokens),0),
       coalesce(sum(current_requests),0),coalesce(sum(current_tokens),0)
FROM buckets HAVING EXISTS(SELECT 1 FROM mode WHERE errors_ready)
