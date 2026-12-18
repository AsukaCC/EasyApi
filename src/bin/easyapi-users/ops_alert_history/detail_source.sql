SELECT id::text, (extract(epoch FROM created_at)*1000000)::bigint AS created_us,
       user_id::text, api_key_id::text AS key_id, group_id::text, account_id::text,
       status_code::bigint AS client_status, is_count_tokens, duration_ms::bigint,
       (SELECT a.platform FROM public.accounts a WHERE a.id=e.account_id) AS source_account_platform,
       jsonb_build_object(
           'phase',error_phase, 'type',error_type, 'error_owner',coalesce(error_owner,''),
           'error_source',coalesce(error_source,''), 'severity',severity,
           'status_code',coalesce(upstream_status_code,status_code,0), 'platform',coalesce(platform,''),
           'model',coalesce(model,''), 'client_request_id',coalesce(client_request_id,''),
           'request_id',coalesce(request_id,''), 'message',coalesce(error_message,''),
           'error_body',coalesce(error_body,''), 'upstream_status_code',upstream_status_code,
           'upstream_error_message',coalesce(upstream_error_message,''),
           'upstream_error_detail',coalesce(upstream_error_detail,''),'upstream_errors',upstream_errors,
           'is_business_limited',is_business_limited, 'client_ip',host(client_ip),
           'request_path',coalesce(request_path,''),'stream',stream,
           'inbound_endpoint',coalesce(inbound_endpoint,''),'upstream_endpoint',coalesce(upstream_endpoint,''),
           'requested_model',requested_model,'upstream_model',coalesce(upstream_model,''),
           'request_type',request_type,'user_agent',coalesce(user_agent,''),
           'auth_latency_ms',auth_latency_ms,'routing_latency_ms',routing_latency_ms,
           'upstream_latency_ms',upstream_latency_ms,'response_latency_ms',response_latency_ms,
           'time_to_first_token_ms',time_to_first_token_ms, 'api_key_prefix',CASE WHEN octet_length(api_key_prefix)=8 AND api_key_prefix ~ '^[a-zA-Z0-9_-]{8}$' AND NOT EXISTS(SELECT 1 FROM public.api_keys k WHERE k.id=e.api_key_id AND k.key=e.api_key_prefix) THEN api_key_prefix ELSE '' END
       )::text AS record
FROM public.ops_error_logs e ORDER BY id
