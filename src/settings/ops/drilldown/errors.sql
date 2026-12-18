SELECT 'error' AS kind,e.id AS stable_id,e.created_us,
       coalesce(nullif(e.record->>'$.request_id',''),e.record->>'$.client_request_id','') AS request_id,
       coalesce(nullif(e.record->>'$.platform',''),nullif(g.platform,''),nullif(a.platform,''),d.source_account_platform,'') AS platform,
       e.record->>'$.model' AS model,d.duration_ms,e.client_status AS status_code,e.id AS error_id,
       e.record->>'$.phase' AS phase,e.record->>'$.severity' AS severity,e.record->>'$.message' AS message,
       e.user_id,e.key_id AS api_key_id,e.account_id,e.group_id,e.record->>'$.stream' AS stream
FROM ops_readable_errors e
LEFT JOIN ops_archived_error_details d ON d.id=e.id
LEFT JOIN groups g ON g.id=e.group_id LEFT JOIN upstream_accounts a ON a.id=e.account_id
WHERE e.created_us>=(SELECT lo FROM bounds) AND e.created_us<(SELECT hi FROM bounds)
  AND e.client_status>=400
