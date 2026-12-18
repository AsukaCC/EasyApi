, stats AS (
    SELECT raw_model AS model,count(*) AS request_count,
           round(avg(CASE WHEN duration_ms>0 AND output_tokens>0 THEN output_tokens*1000.0/duration_ms END),2) AS avg_tokens_per_sec,
           round(avg(first_token_ms),2) AS avg_first_token_ms,coalesce(sum(output_tokens),0) AS total_output_tokens,
           cast(coalesce(round(avg(duration_ms)),0) AS INTEGER) AS avg_duration_ms,
           count(first_token_ms) AS requests_with_first_token
    FROM usage WHERE raw_model GLOB 'gpt*' GROUP BY raw_model
), page AS (
    SELECT * FROM stats ORDER BY request_count DESC,model LIMIT ?5 OFFSET ?6
)
SELECT count_models.total,page.* FROM (SELECT count(*) AS total FROM stats) count_models
LEFT JOIN page ON 1 ORDER BY page.request_count DESC,page.model
