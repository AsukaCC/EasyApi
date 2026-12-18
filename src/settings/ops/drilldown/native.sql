SELECT 'success' AS kind, m.id AS stable_id, m.measured_us AS created_us,
       m.public_request_id AS request_id, coalesce(nullif(g.platform,''),a.platform,'') AS platform,
       coalesce(m.bedrock_upstream_model,m.vertex_upstream_model,m.model) AS model, m.duration_ms, NULL AS status_code, NULL AS error_id,
       NULL AS phase, NULL AS severity, NULL AS message,
       m.user_id,m.key_id AS api_key_id,m.account_id,m.group_id,m.raw_stream AS stream
FROM visible_native_usage_history m
LEFT JOIN groups g ON g.id=m.group_id LEFT JOIN upstream_accounts a ON a.id=m.account_id
WHERE m.measured_us>=(SELECT lo FROM bounds) AND m.measured_us<(SELECT hi FROM bounds)
