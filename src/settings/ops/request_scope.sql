, usage AS (
    SELECT m.measured_us,m.group_id,g.platform AS group_platform,coalesce(nullif(g.platform,''),a.platform) AS platform,
           m.duration_ms,m.first_token_ms,m.output_tokens,m.raw_kind,coalesce(m.bedrock_upstream_model,m.vertex_upstream_model,m.model) AS raw_model,
           (m.image_endpoint IS NOT NULL OR m.mode='image') AS image,m.input_tokens+m.output_tokens+m.cache_create+m.cache_read AS tokens
    FROM visible_native_usage_history m LEFT JOIN groups g ON g.id=m.group_id LEFT JOIN upstream_accounts a ON a.id=m.account_id
    WHERE (SELECT native_dispatch FROM mode)=1 AND m.measured_us>=?1 AND m.measured_us<?2
      AND (?3='' OR coalesce(nullif(g.platform,''),a.platform)=?3) AND (?4 IS NULL OR m.group_id=?4)
    UNION ALL
    SELECT m.measured_us,m.group_id,g.platform,coalesce(nullif(g.platform,''),m.source_account_platform),
           m.duration_ms,m.doc->>'first_token_ms',m.output_tokens,m.raw_kind,m.raw_model,
           (m.doc->>'image_count'<>0 OR m.doc->>'image_output_tokens'<>0 OR m.mode='image'),m.input_tokens+m.output_tokens+m.cache_create+m.cache_read
    FROM legacy_usage_history m LEFT JOIN groups g ON g.id=m.group_id
    WHERE (SELECT native_dispatch FROM mode)=0 AND m.measured_us>=?1 AND m.measured_us<?2
      AND (?3='' OR coalesce(nullif(g.platform,''),m.source_account_platform)=?3) AND (?4 IS NULL OR m.group_id=?4)
), errors AS (
    SELECT created_us,group_id,platform,status_code,coalesce(upstream_status_code,status_code,0) upstream_status,
           ops_business_limited limited,ops_provider provider,ops_switches switches
    FROM user_error_events WHERE (SELECT native_dispatch FROM mode)=1 AND is_count_tokens=0 AND created_us>=?1 AND created_us<?2
      AND (?3='' OR platform=?3) AND (?4 IS NULL OR group_id=?4)
    UNION ALL
    SELECT created_us,group_id,platform,status_code,coalesce(upstream_status_code,status_code,0),business_limited,provider,switches
    FROM ops_imported_errors WHERE (SELECT native_dispatch FROM mode)=0 AND created_us>=?1 AND created_us<?2
      AND (?3='' OR platform=?3) AND (?4 IS NULL OR group_id=?4)
)
