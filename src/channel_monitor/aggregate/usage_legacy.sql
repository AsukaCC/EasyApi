SELECT m.measured_us / 60000000 * 60000000 bucket_us,
    lower(CASE WHEN g.platform='composite' THEN nullif(m.source_account_platform,'')
               ELSE coalesce(nullif(g.platform,''),nullif(m.source_account_platform,'')) END) platform,
    coalesce(m.group_id,'00000000-0000-0000-0000-000000000000') group_id,
    coalesce(nullif(trim(m.original_requested_model),''),nullif(trim(m.raw_model),''),'unknown') model,
    m.user_id,coalesce(nullif(m.doc->>'request_id',''),'usage:'||m.id) request_key,m.raw_kind,
    cast(m.actual_cost AS NUMERIC)>0 paid,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,
    m.doc->>'first_token_ms' first_token_ms,m.duration_ms
FROM legacy_usage_history m LEFT JOIN groups g ON g.id=m.group_id
WHERE m.measured_us>=?1 AND m.measured_us<?2
