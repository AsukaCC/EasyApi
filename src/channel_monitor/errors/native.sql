SELECT created_us,lower(coalesce(nullif(trim(platform),''),'unknown')) platform,
    coalesce(group_id,'00000000-0000-0000-0000-000000000000') group_id,
    coalesce(nullif(trim(model),''),'unknown') model,kind,status_code status,
    coalesce(upstream_status_code,0) upstream,coalesce(monitor_sample_category,monitor_category,{category}) category,
    coalesce(monitor_sample,message) message,coalesce(monitor_sample_tag,message) tag
FROM (SELECT e.*,kind error_type,CASE phase WHEN 'upstream' THEN 'provider' WHEN 'internal' THEN 'system' ELSE '' END error_owner,
    lower(kind||' '||message||' '||error_body) diagnostic
    FROM user_error_events e
    WHERE e.created_us>=?2 AND e.created_us<?3 AND e.is_count_tokens=0 AND (e.status_code>=400 OR e.kind='cyber_policy')
      AND NOT EXISTS(SELECT 1 FROM user_error_events newer WHERE newer.monitor_request=e.monitor_request
        AND newer.is_count_tokens=0 AND (newer.status_code>=400 OR newer.kind='cyber_policy')
        AND (newer.created_us,newer.id)>(e.created_us,e.id)))
