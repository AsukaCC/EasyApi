INSERT INTO monitor_latency_histograms(bucket_us,platform,group_id,model,user_id,metric,upper_bound_ms,sample_count)
SELECT bucket_us,platform,group_id,model,audience,metric,
    CASE WHEN ms<=50 THEN 50 WHEN ms<=100 THEN 100 WHEN ms<=250 THEN 250 WHEN ms<=500 THEN 500
         WHEN ms<=1000 THEN 1000 WHEN ms<=2000 THEN 2000 WHEN ms<=3000 THEN 3000 WHEN ms<=5000 THEN 5000
         WHEN ms<=8000 THEN 8000 WHEN ms<=10000 THEN 10000 WHEN ms<=15000 THEN 15000 WHEN ms<=30000 THEN 30000
         WHEN ms<=60000 THEN 60000 WHEN ms<=120000 THEN 120000 WHEN ms<=300000 THEN 300000
         WHEN ms<=600000 THEN 600000 ELSE 2147483647 END, count(*)
FROM (
    SELECT bucket_us,platform,group_id,model,
           CASE WHEN personal THEN user_id ELSE '00000000-0000-0000-0000-000000000000' END audience,
           metric,CASE metric WHEN 'ttft' THEN first_token_ms ELSE duration_ms END ms
    FROM monitor_usage_window CROSS JOIN (SELECT 0 personal UNION ALL SELECT 1)
    CROSS JOIN (SELECT 'ttft' metric UNION ALL SELECT 'duration') WHERE paid
) WHERE audience IS NOT NULL AND ms>=0
GROUP BY 1,2,3,4,5,6,7
