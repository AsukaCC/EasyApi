WITH routes AS (
    SELECT id,fallback_mode,backup_proxy_id,
        json_build_object('status',status,'expires_at',floor(extract(epoch FROM expires_at))::bigint,
            'expiry_warn_days',expiry_warn_days) AS settings,
        json_build_object('protocol',protocol,'host',host,'port',port,'username',username,'password',password) AS endpoint,
        count(*) OVER (PARTITION BY protocol,host,port,coalesce(username,''),coalesce(password,'')) AS matches
    FROM public.proxies WHERE deleted_at IS NULL
), policies AS (
    SELECT r.id,r.endpoint,
        r.matches<>1 OR ((r.fallback_mode='proxy' OR r.backup_proxy_id IS NOT NULL) AND
            (b.id IS NULL OR b.id=r.id OR b.matches<>1)) AS unresolved,
        json_build_object('mode',r.fallback_mode,'backup_recorded',true,'backup',b.endpoint,
            'settings',r.settings,'backup_settings',b.settings) AS policy
    FROM routes r LEFT JOIN routes b ON b.id=r.backup_proxy_id
)
