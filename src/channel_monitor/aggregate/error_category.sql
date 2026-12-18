CASE
    -- Keep in lockstep with service.ClassifyChannelMonitorV2Error needles.
    WHEN error_type = 'cyber_policy' OR (diagnostic LIKE '%content policy%' OR diagnostic LIKE '%content_policy%' OR diagnostic LIKE '%safety policy%' OR diagnostic LIKE '%moderation%' OR diagnostic LIKE '%blocked keyword%') THEN 'content_policy'
    WHEN status_code = 401 OR upstream_status_code = 401 OR (diagnostic LIKE '%unauthorized%' OR diagnostic LIKE '%invalid api key%' OR diagnostic LIKE '%invalid_api_key%' OR diagnostic LIKE '%authentication%' OR diagnostic LIKE '%api_key_disabled%') THEN 'authentication'
    WHEN (diagnostic LIKE '%context window%' OR diagnostic LIKE '%context length%' OR diagnostic LIKE '%maximum prompt length%' OR diagnostic LIKE '%too many tokens%' OR diagnostic LIKE '%max_tokens%') THEN 'context_limit'
    WHEN (diagnostic LIKE '%failed to deserialize%' OR diagnostic LIKE '%missing required parameter%' OR diagnostic LIKE '%invalid request%' OR diagnostic LIKE '%invalid_request%' OR diagnostic LIKE '%tool_choice%') THEN 'invalid_request'
    WHEN (diagnostic LIKE '%does not support the requested model%' OR diagnostic LIKE '%not supported by any configured account%' OR diagnostic LIKE '%model not supported%' OR diagnostic LIKE '%unsupported model%') THEN 'model_unsupported'
    WHEN (diagnostic LIKE '%group not allowed%' OR diagnostic LIKE '%group_not_allowed%' OR diagnostic LIKE '%group access%') THEN 'group_access'
    WHEN (diagnostic LIKE '%run out of credits%' OR diagnostic LIKE '%insufficient balance%' OR diagnostic LIKE '%insufficient quota%' OR diagnostic LIKE '%subscription%' OR diagnostic LIKE '%quota exceeded%' OR diagnostic LIKE '%billing hard limit%') THEN 'quota_or_balance'
    WHEN (diagnostic LIKE '%no available accounts%' OR diagnostic LIKE '%no healthy account%' OR diagnostic LIKE '%no healthy upstream account%' OR diagnostic LIKE '%failover budget exhausted%' OR diagnostic LIKE '%account pool%') THEN 'account_pool_unavailable'
    WHEN status_code = 429 OR upstream_status_code = 429 OR (diagnostic LIKE '%rate limit%' OR diagnostic LIKE '%rate_limit%' OR diagnostic LIKE '%high demand%' OR diagnostic LIKE '%overloaded%' OR diagnostic LIKE '%concurrency limit%' OR diagnostic LIKE '%capacity%') THEN 'rate_or_capacity'
    WHEN status_code IN (408,504) OR (diagnostic LIKE '%timeout%' OR diagnostic LIKE '%deadline exceeded%' OR diagnostic LIKE '%error code: 524%' OR diagnostic LIKE '%gateway time-out%' OR diagnostic LIKE '%gateway timeout%') THEN 'timeout'
    WHEN (diagnostic LIKE '%transport%' OR diagnostic LIKE '%stream_read_error%' OR diagnostic LIKE '%connection reset%' OR diagnostic LIKE '%connection refused%' OR diagnostic LIKE '%tls%' OR diagnostic LIKE '%http2%' OR diagnostic LIKE '%missing terminal event%' OR diagnostic LIKE '%unexpected eof%') THEN 'transport_or_stream'
    WHEN status_code = 403 OR upstream_status_code = 403 THEN 'upstream_forbidden'
    WHEN status_code = 404 OR upstream_status_code = 404 THEN 'not_found'
    WHEN status_code = 499 OR (diagnostic LIKE '%client cancelled%' OR diagnostic LIKE '%client canceled%' OR diagnostic LIKE '%context canceled%') THEN 'client_cancelled'
    WHEN upstream_status_code >= 500 OR (error_owner = 'provider' AND status_code >= 500) THEN 'upstream_5xx'
    WHEN status_code >= 500 OR error_type = 'internal' OR error_owner = 'system' THEN 'internal'
    ELSE 'other' END
