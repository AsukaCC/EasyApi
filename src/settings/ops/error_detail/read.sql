e.id,e.created_us,e.user_id,e.key_id,e.group_id,e.account_id,
       u.email AS user_email,k.name AS key_name,k.deleted_at IS NOT NULL AS deleted_key,
       g.name AS group_name,a.name AS account_name,
       coalesce(r.resolved,0) AS resolved,r.resolved_us,r.resolved_by, resolver.email AS resolver_email
FROM ops_readable_errors e
LEFT JOIN users u ON u.id=e.user_id
LEFT JOIN personal_keys k ON k.id=e.key_id
LEFT JOIN groups g ON g.id=e.group_id
LEFT JOIN upstream_accounts a ON a.id=e.account_id
LEFT JOIN ops_error_resolutions r ON r.id=e.id
LEFT JOIN users resolver ON resolver.id=r.resolved_by
